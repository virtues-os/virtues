# Document contract: pages on a Yjs tree

**Status:** Built, slices 0 to 7 (2026-10-07 to 2026-10-13). The contract is
at version 4, block pages are the default, and CodeMirror has left the app,
the chat composer included. What is left is the server's markdown paths, the
pages still in markdown, and the device and model checks that were never run.

Pages moved from a markdown string in CodeMirror to a Yjs XML tree edited with
Tiptap's MIT core, under one contract file that the browser and the Rust
server both read. What was decided and measured is in
[record/document-contract.md](../record/document-contract.md). How it works
now is [build/document.md](../build/document.md).

**Delete this plan when:** every page is a tree page and the Y.Text page paths
are deleted.

## What is built

| Slice | What it did | Where |
|---|---|---|
| 0. Foundations | yrs 0.28; the contract and the Rust that interprets it; a conformance test over one corpus; the contract version checked on the page socket before an update is applied | `crates/virtues-document`, `server/yjs.rs` (close codes 4426 and 4422) |
| 1. Both formats on the server | `app_pages.format` is `markdown` or `tree`, and every reader and writer of page text routes on it. `content` stays the markdown export. Publishing was ported | migration 0048, `server/yjs.rs`, `api/publish_page.rs` |
| 2. The editor | Tiptap on the contract's schema, with the inline AI writer on tree transactions and a read-only View as markdown | `components/pages/DocumentEditor.svelte`, `lib/document/`, `ai/treeAiSession.ts` |
| 3. The model's tools | Reads return canonical HTML with block ids and a read base; writes are block ops that name it. Read bases are durable | `tools/page_editor.rs`, `app_page_read_bases`, `api/page_reads.rs` |
| 4. Widgets | mention, media, h1 to h6, table alignment, callout, site | `contract.json`, `components/pages/nodes/` |
| Gate | A new user page is created as blocks unless `VIRTUES_TREE_PAGES=0` | `api/pages.rs` |
| 5. Move user pages | At startup and as each is opened, unless `VIRTUES_CONVERT_PAGES=0`. A page that would lose text stays markdown and opens read only | `api/page_convert.rs`, `virtues pages convert` |
| 6. Move articles | Contract 2's `footnote`, `figure` and `veil`. An article moves at first open. The edition is the page's export | `api/block_move.rs`, migration 0051, `YjsState::draft`, `write_draft`, `revise_ops` |
| 7. Delete the old way, in the app | The CodeMirror page editor is gone, and the composer runs on the block editor's kernel | 89a92d99e |

The model reads and writes HTML. ProseMirror's JSON was considered as the
write format and rejected: models write HTML fluently and JSON trees poorly,
the JSON is several times noisier for the same paragraph, and a bracket out of
place fails the whole write where a bad tag fails one block. Do not reopen
without a measurement on the production models.

## What is left

### The server's markdown paths

Markdown pages still exist: a page that could not move, an article nobody has
opened, a server with a switch off. So the server keeps the Y.Text page paths
in `server/yjs.rs` (`state_from_text`, `extract_text_content`,
`apply_text_edit`), the find/replace form of `edit_page` and of
`virtues page edit`, `format = 'markdown'`, and the 4409 close an older app's
markdown binding gets. All of it goes once every page is a tree.

- **Open for the owner:** whether to move a page that cannot move cleanly,
  losing what the move reports.
- Unopened articles stay markdown until first open. A flag to move them all
  (`--include-unopened`) is not built. It would give one uniform state at the
  cost of re-drafting days nobody has read.
- An empty `find` replaces a whole markdown page with no check
  (`apply_text_edit`). The block tools have no unchecked whole-page write.

### Release order

- The app's floor is `MIN_BOX_API` 4 (`lib/boxApi.ts`). An app above its
  server's contract opens every block page read only and says "Your server
  needs an update" (`TREE_CONTRACT > box_contract`, `lib/yjs/document.ts`).
- A page's contract stamp only rises (`PageDoc::raise_for_writer`), and every
  socket below the new stamp is closed. So a server release that raises the
  contract ships before the apps that carry it. Phones and Macs update
  themselves ahead of their server.

### Checks that were never run

The gate asked for both before block pages became the default. They became
the default without them.

- **Devices.** A physical iPhone in the Tauri web view: dictation, selection
  handles, IME composition (Japanese, Chinese) while the model edits the same
  block, the keyboard accessory, a widget's controls by touch. Two devices on
  one page with the model writing. A page of thousands of blocks and a dozen
  sites on a phone, since ProseMirror renders the whole document and every
  site is an iframe. A file uploaded from the phone with the laptop showing it
  arrive, and the phone's app closed mid-upload.
- **The converter on a phone.** A 256 KiB paste converts in under 300 ms on
  the reference iPhone, or `EDITOR_MAX_BYTES` comes down. It loads under the
  server's and both apps' content security policies, and on a first open over
  the relay with nothing cached. An app shell older than `'wasm-unsafe-eval'`
  pastes markdown as text.
- **Android**, if [cross-platform-apps-plan.md](cross-platform-apps-plan.md)'s
  app can edit pages by then. Keyboard input is ProseMirror's weakest platform.
- **The model.** Fixed real edit tasks on real pages, run against the
  production chat models and the skill runner's, counting refusals, recoveries
  on retry and wrong edits.

[mobile-ux-plan.md](mobile-ux-plan.md) defers the phone editor to a "pages
editor roadmap". This list is that roadmap.

### Smaller open items

- **Uploads need a table.** A page's file is stored under its own id, so the
  same file given twice is stored twice, and upload status is kept in memory
  (`STALLED_AFTER`, 2 minutes), lost on a restart. `app_media_uploads` (id
  with a CHECK on its shape, the bound Drive file never changed once set,
  state read from timestamps) would keep content-addressed storage and let any
  device "Choose a file" for a block whose upload never finished. Keep the
  `file_` id shape, which ref indexing and tab restore read.
- **A table row too long for any read** is listed whole, since its cells carry
  no id (`page_reads::opens`). An edit that would take the blocks in its cells
  is refused until they are read by id. Opening a row through its cells would
  make reading easier and does not change safety.
- **Replacing a block that holds an inline widget** was a whole-block swap in
  the spike. Patch the text around the widget so a person's caret stays put.
- **The converter's `regex`** was a quarter of its WebAssembly module. A small
  content-match automaton, as ProseMirror's `ContentMatch`, would save about
  85 KB gzip.
- **`revise_ops`'s similarity threshold** (`SIMILAR`, 0.5 in
  `crates/virtues-document/src/diff.rs`) is a guess. Measure it on rewrite
  pairs.
- **`escape_md` escapes more than it must** (`&`, `_`, `*`, `~`, `<`, `[`,
  `]` everywhere). The convert run's `changed_by` counts are the measure for
  narrowing it.
- **A read of an unopened article moves it.** A read could serve a converted
  copy without moving, at the cost of a second path.
- **Rows of pipes with no rule row.** Some day pages hold them, and no
  markdown renderer draws them as a table. The move keeps them as one
  paragraph. Whatever wrote them should write the rule row.
- The four page tools share the chat mode's "pages" group budget
  (`tool_definitions_stay_inside_their_budgets` in `api/chat_mode.rs`), which
  runs out before the sudo total does.

## Traps

The failure classes are in the record. These five are fixed in code and stay
true for anyone changing it.

1. **The server must validate an update before applying and rebroadcasting
   it.** A check at save time is too late, because stale peers have already
   acted on it.
2. **A tree page with a NULL `yjs_state` is an error, never a reseed** from
   `content`. The reseed would be the lossy markdown export, and widgets would
   be lost.
3. **Browser IndexedDB copies sync back on reconnect.** They are keyed by
   format and lineage so a converted page ignores its old copy, and the fast
   path does not bind a tree page until the server has confirmed the contract.
4. **A state vector does not move on deletion,** so it cannot key a read base.
   Read bases are keyed by a hash of the tree and stored in a table, because
   the doc cache dies when idle and at the nightly restart.
5. **The editor writes nothing after a wait.** A paste that waited on the
   server's converter, or an upload that waited for its address, raced undo
   and every other device. A paste converts in the page (the crate's converter
   as WebAssembly), and a file's block goes in at once at its final address.

Also: a read's text and its base come from one value
(`virtues_document::Shown`), the base stores each block separately (`Seen`),
and a batch is checked by its effect on the whole page (`check_ops`). When a
base was filled from the page instead of from what a read showed, a write
could change blocks no read had shown.

## Other plans this touches

- [publishing-plan.md](publishing-plan.md): its guest checklist ticks (wave
  2) and co-editing on the page CRDT (wave 4) should target block ops. The
  page view at 210 mm and the print rules are built for pages; the frozen
  bundle's paged print is that plan's.
- [day-article-plan.md](day-article-plan.md): the article is a block page once
  opened, since slice 6. Its footnotes, figure fence and veil spans are the
  contract's nodes.
- [record/article-resolution.md](../record/article-resolution.md): "the owner
  edited this" compares the page's export with the stored edition. Writers
  store the export as their edition, or every article reads as owner-edited.

## Not in this plan

Live A4 pagination, Tiptap's paid extensions and hosted services, comments,
and chat messages.
