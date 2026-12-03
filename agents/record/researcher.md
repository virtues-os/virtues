# Researcher: corpus, annotation, and the OCR spike

**Written 2026-10-20; the projects record was merged in on 2026-12-01.** The
researcher work was planned 2026-07-20 and revised the same day after a
review against the code. This record covers what was built: the corpus (D1),
reading and annotation (D2), sending a highlight to a page (D4.1), the
container they sit in, how answers cite, and why OCR was cut. What is still
open is in [researcher-plan.md](../plan/researcher-plan.md).

The target user is a researcher, PhD student or academic. The reference
products were NotebookLM (answers cite their sources), Heptabase (highlight
to note) and Zotero (references), working over the owner's own data.

Retrieval is local: the corpus, the index and the annotations stay on the
server. Chat excerpts go to the model the owner chose, so the claim is
"retrieval is local" and never "nothing leaves the server".

## The container is a thread that references its items

- **Names.** A Space became a Notebook on 2026-07-09, a Project on
  2026-09-21 (migration 0029) and a thread in migration 0080 (`app_threads`,
  `app_thread_items`). Ids were never rewritten. Every thread id is `nb_…`
  (`ids::THREAD_PREFIX`), because the prefix is in ref URLs, pins, member
  rows and stored JSON on live servers.
- **Members are references.** A member is a row in `app_thread_items` with a
  ref URL: a page, a day, a person, a chat, a drive file, a link. A PDF, an
  email conversation, a person and a day can share one retrieval scope. A
  thread cannot be a member of a thread, and it has many chats.
- **Roles.** `library` grounds chat and is the default. `manuscript` is the
  owner's own draft, kept out of retrieval so it is never cited back as a
  source. `pin` is navigation only.

## Decisions (2026-07-20)

Code comments cite these by number.

0. **No "Library" noun.** A container with a Library inside it contradicted
   the reference model. Items are in the thread, and the verb was "Add to
   project". Where older text says "Library", read "the thread's items".
1. **Every upload is extracted.** Every text-bearing drive file is
   extracted, chunked and embedded. Membership scopes and weights retrieval
   and never triggers ingestion.
2. **"Open" and "Scoped" chat** (`ScopeMode::Weighted | Exclusive` in
   `search/query.rs`). Open searches everything and adds a boost to members
   in z-space. The boost is additive because z-scores go negative, and a
   multiplier would invert rankings. Scoped filters to the members and adds a
   grounded prompt line (`SCOPED_CHAT_LINE`); an empty scope returns nothing.
   Members resolve on every search call, so a file added mid-chat counts at
   once. The per-chat toggle has left the app: every chat sends
   `chatMode: 'open'`, `scoped` still works on the wire, and a thread's
   `answers_from` (0 to 1) sets the reach, from only its items near 0 to
   everything with no boost near 1.
3. **Anchors use quotes, never offsets.** The Rust extractor's character
   offsets do not reliably index pdf.js's text layer, because reading order
   and whitespace differ.
   - A chunk citation is self-contained: `?page=N&q=<short quote>`, landed
     by searching the pdf.js text layer. There is no resolve endpoint, and
     links survive re-extraction, since chunk ids are ephemeral.
   - A highlight anchors by quote with prefix and suffix, page, and
     normalized rects captured in the viewer. Its deep link is
     `?page=N&hl=<annotation_id>`; annotations are durable rows.
   - Chunks store `char_start` and `char_end` for bookkeeping only.
4. **No whiteboard.** Heptabase's canvas is out. Its highlight to excerpt to
   note loop is in, targeting Pages.
5. **No OCR** (see below).
6. **No Crossref in v1.** Titles and DOIs of what someone reads, including
   unpublished drafts, must not leave the server by default. Crossref may
   return as an explicit opt-in.
7. **Chunking** is paragraph-aware: about 400 to 600 tokens with 10 to 15%
   overlap. Chunks may cross pages and anchor by `page_num` (the starting
   page), a char range and a leading quote (`extraction/chunker.rs`).
8. **No chat-stream protocol change.** Citations are built in the client
   from tool-output parts: `semantic_search` returns a `ref` per hit. Before
   adding a server citation event, check the native iOS app, which also
   reads the stream.

## Citations are refs

**Decided 2026-07-10.** The model cites by writing an ordinary markdown link
to the `ref` a tool returned, and the ref system supplies the chip, the
preview and the navigation. There is no citation syntax, schema or stream
event. The system prompt's `<citations>` block (`agent/prompt.rs`) says to
cite load-bearing claims, never to invent a ref and never to cite one source
twice in a row. A computed figure cites the query that produced it.

Every search hit has a viewer. A raw record opens at
`/record/<ontology>/<id>`, a document chunk at
`/drive/<file id>?page=N&q=<quote>` and a highlight at `?hl=<id>`. The first
cut cited the entity a record was about. That was reversed so a citation
opens the source itself.

## What was built

- **D1, corpus.** `virtues-core/src/extraction`, the `document_extraction`
  action, the `uploaded_document` ontology over `extracted_document_chunks`,
  drive-file members resolved into thread scope (`resolve_project_scope`),
  and per-file `extraction_status` in Drive.
- **D2, reading and annotation.** `app_marginalia` (highlights and margin
  notes, global to the file), the `PdfPane` annotation layer, citation
  landing (`?q=` and `?hl=`), the `document_marginalia` ontology, and export
  (`GET /api/annotations/export`).
- **D4.1, send a highlight to a page.** A blockquote and a ref link,
  appended through the Yjs document (`POST /api/pages/:id/append`) so an
  open editor is not overwritten.

## OCR: spiked and cut, 2026-07-21

Decision: no OCR. Quantized recognition could not reach the accuracy a
research corpus needs on the Q6A, and the feature would help few files:
pdfium already reads every born-digital PDF, so OCR adds only scans and
image uploads. For a few scans, CPU-only OCR at 7.4 s/page in a background
job would have been enough.

Measured on the Dragon Q6A (QCS6490, HTP v68) through Qualcomm AI Hub, with
PP-OCRv5 mobile det and rec (ONNX, Apache-2.0):

| Finding | Result |
|---|---|
| det on NPU | 23.9 ms/page, 225/225 layers on NPU |
| rec backbone on NPU (split head) | 1.92 ms/line, 164/164 layers on NPU |
| rec neck and CTC on CPU | 4.61 ms/line |
| split correctness (float) | 25/25 lines byte-identical to monolithic |
| w8a8 quantized accuracy | 85.0% of characters |
| w8a16 quantized accuracy | 93.4% weak calibration, 94.11% rich |
| w16a16 / int16 | does not compile on v68 (graph-compose error 14) |
| fp16 on NPU | unsupported; v68 is an integer engine |

Richer calibration added 0.7 points, so the loss comes from int8 weight
quantization and tuning will not recover it. About one wrong character in
17 corrupts citations and embeddings.

If OCR is revived, these keep accuracy: detection on the NPU with float
recognition on the CPU (about 2.1 s/page, 3.5 times faster than all-CPU), an
earlier split point, or fp16 recognition on the Adreno 643 GPU (speed
untested). The VLM document parsers (PaddleOCR-VL, Surya, DeepSeek-OCR) do
not fit the QCS6490 NPU.
