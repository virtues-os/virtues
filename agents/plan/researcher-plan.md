# Researcher: what is left

**Status:** Partly built. Everything below is unbuilt unless it says
otherwise. Delete this plan when the list is empty.

What was built (the corpus, reading and annotation, sending a highlight to a
page) and the decisions behind it are in
[record/researcher.md](../record/researcher.md).

## D2: two annotation items

1. **Quote anchors in TextPane:** the same highlight model on text files
   (simpler rendering, no rects).
2. **A project "Highlights" view** that collects annotations across a
   project's items.

## D3: scholar layer (Zotero-level, local only), about 3 days

1. **Migration `app_document_meta`:** `(file_id PK/FK CASCADE, title, authors JSONB,
   year, venue, doi, citekey UNIQUE, abstract, meta_source, updated_at)`.
2. **Local metadata extraction** in the cron: PDF XMP/Info dict plus
   first-page heuristics (title, author and DOI regex). No network calls.
3. **A metadata edit form.** The heuristics will be wrong, so this is where
   the owner corrects them, and it is what keeps citekeys and BibTeX correct.
4. **Citekeys** (`author2026word`) with collision suffixes.
5. **References view:** the project's documents as a bibliography grid
   (UniversalDataGrid): authors, year, title, venue, status.
6. **BibTeX export** (`GET /api/threads/:id/bibtex`, since a project's API
   is under `/api/threads` in code) and copy-citekey.
7. **Dedup:** SHA-256 (exists) plus a DOI match, shown as "already in Drive".

## D4: the rest of the reading-to-writing path

1. **Annotation export per project.** Per file is built
   (`GET /api/annotations/export`).
2. Polish: keyboard shortcuts for colors, item counts, empty states that show
   how highlight-to-page works.

## Risks

- **Quote landing can miss** when the extractor's text and pdf.js's text
  differ too much. Fallback: land on the page only; tune the snippet length.
- Citekey quality depends on the metadata heuristics; the edit form is the
  check.

## Open questions

- Chunk hits in tool output should carry the document title and page, so the
  model cites by name ("per Smith 2024, p. 6") instead of by filename.
- **Trash:** a project item whose file is in the trash should show an "in
  trash" chip and be excluded from scope resolution.
- **Shared pages:** the per-page share routes this question was about are
  gone. A shared page is now a frozen bundle
  ([publishing-plan.md](publishing-plan.md)). Confirm that no chunk or
  annotation data is written into a bundle.
- Highlights that span a page boundary: disallow in v1 (anchors are per page).
- Add-to-project: drag and drop, plus an "add from Drive" picker, which ships
  if it is trivial and otherwise right after.

## Project steps that never shipped

- **Room briefing.** Only the owner ever writes `current_status`. The design
  was an automatically maintained summary of the project's state, fed by the
  novelty engine (designed, not built), shown on Home.
- **Map.** The explicit-ref graph is built (`threads::thread_graph`,
  `GET /api/threads/:id/graph`) and the project page reads it for its links.
  A "Mentions" filter on the member grid was not found in the code. The
  designed tab (hubs = key texts, orphans = materials nothing references yet)
  did not ship.
- **Smart membership.** "Everything tagged X" or "everything referencing
  [@Person]" as a rule instead of hand-filed items. Tags were the intended
  input; no tag table or column was found in the schema.
- **Watch.** Change detection and re-fetch for external materials. Nothing
  fetches a project's external material today; the box's URL fetcher
  (`virtues-core/src/fetch`) serves bookmarks.

## Out of scope for v1

A whiteboard or spatial canvas; OCR and the VLM document parsers (see the
record); Crossref or other network metadata; URL/YouTube snapshot ingestion;
a Zotero/BibTeX importer (the schema can receive it later); literature
discovery; audio overviews; automatic NER concept maps; linking successive
drafts of a manuscript; chunks in ⌘K global search; a server citation stream
event; and unifying chat attachments with Drive, which touches the message
parts schema and every client.
