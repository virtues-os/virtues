# The document contract, as built

A page is a Yjs XML tree edited with Tiptap's MIT core, under one contract
file (`crates/virtues-document/contract.json`) that the browser and the Rust
server both read. The chat composer runs on the same editor, and CodeMirror
has left the app. How it works now is
[build/document.md](../build/document.md). This record keeps what was
decided and why, the measurements taken along the way, the failure classes
found, and what is still open.

## Decisions, by date

**2026-09-14: every text surface on CodeMirror, the document a markdown
string.** The question was whether a tree editor with a markdown converter
could be the one kernel for pages and chat. It was rejected because the
converter reformats a document on open. The model's edit tools anchored on
exact text spans and pages synced as a Yjs text buffer, so a reformat was a
write that no person and no model had made.

**2026-10-07: a page is a Yjs tree.** The tree is the stored document, so
nothing converts on open and the 2026-09-14 objection does not apply.

- The contract names every node, mark and attribute and the HTML each reads
  from and writes to. The browser builds its schema from it (`schema.ts`);
  the server checks every write against it. Tiptap supplies behavior
  (keymaps, commands, collaboration) and no schema.
- The model reads canonical HTML with block ids and writes block ops that
  name the base it read. The server refuses anything outside the contract
  with a message the model can act on.
- `app_pages.content` stores the markdown export, so search, embeddings and
  the wiki's readers keep reading text.
- Why move: pages needed many widgets and print. CodeMirror treats a widget
  as a foreign object it measures and routes the caret around. Margin on a
  widget root sent the caret to position 0, and late-loading images broke
  the arrow keys.
- Tiptap's paid extensions and hosted services are not used. Live A4
  pagination was not built; a page view and a print stylesheet cover A4.

**2026-10-13: block pages on by default, without the release gate.** The
owner decided that the move from markdown only has to be good enough.
`VIRTUES_TREE_PAGES` and `VIRTUES_CONVERT_PAGES` are on unless set to `0`
and stay as kill switches. Startup moves every markdown user page, and
`GET /api/pages/:id` moves one that startup missed
(`page_convert::convert_on_open`). `VIRTUES_TREE_ARTICLES` and
`VIRTUES_CONVERT_ARTICLES` stay off unless set to `1`. `MIN_BOX_API` rose to
4, the first API version with contract 2, so an app refuses an older server
and shows "Your server needs an update".

**2026-10-20: the composer moved to the block editor.** It had stayed on
CodeMirror because reading markdown into ProseMirror lost text silently, and
the composer's document must be the exact string the model receives. The
contract's own tools removed that problem. Markdown is read by the crate's
converter, compiled to WebAssembly (`converter.ts`), and written by the
page's export (`markdown.ts`), which `conformance.test.ts` keeps byte for
byte equal to the server's `render::markdown`. A draft opens as the
converter reads it only when that reading writes back the same text, and as
plain text otherwise (`readMessage`), so opening a message cannot change it.
A message uses part of the contract (`MESSAGE` in `message.ts`): headings,
tables, media and to-dos stay text, because the thread shows a message as
typed.

## Measurements

**Markdown through a tree editor and back, 2026-09-14.** 89 repo docs were
parsed and serialized, then compared as rendered HTML with whitespace
normalized. prosemirror-markdown 1.13.7 with its default schema returned 17
render-identical. `@tiptap/markdown` 3.31.3 with table and task-list
extensions returned 51 render-identical and 0 byte-identical.

**`@tiptap/markdown` 3.31.4 on the contract's schema, 2026-10-21.** The
question was whether it could replace the crate's converter and export. It
was run over the crate's corpus (`tests/corpus/cases.json`, `markdown.json`).

| Measure | Count |
|---|---|
| Export equal to ours, trailing newline aside | 87 of 190 |
| Export loses node types or text on read-back | 74 of 190 |
| Export differs in format only | 29 of 190 |
| Export empty where ours is not | 18 of 190 |
| Its own export changes on a second round trip | 12 of 190 |
| Import gives the same document as ours | 26 of 55 |
| Import gives the same text as ours | 33 of 55 |
| Import throws | 1 of 55 |

It was not adopted. Format-only differences already break the byte parity
that keeps the model's edits anchored, and fixing the losses means writing a
serializer and a tokenizer for about twelve node and mark types. Two things
would reopen it: the server's markdown paths moving off Rust, or the
extension gaining a pluggable text escaper and list numbering that keeps
each item's number.

**The contract spike, 2026-10-07.** A scratch build (Rust server on yrs
0.28, Tiptap 3.31 in the browser) ran 70 hand-written HTML cases, 19 of them
outside the contract.

| Check | Result |
|---|---|
| Canonical HTML is a fixed point across Rust and ProseMirror | 51 of 51 |
| A tree Rust writes to Yjs reads back the same in Tiptap's binding | 51 of 51 |
| A tree Tiptap writes to Yjs reads back the same in Rust | 51 of 51 |
| Raw input parses to the same tree on both sides | 47 of 51 |
| Out-of-contract input refused by Rust | 19 of 19 |
| Out-of-contract input accepted and changed by ProseMirror | 19 of 19 |

The converter moved 132 repo docs with no character lost: 115 unchanged and
17 with reported notes. The export read back as the same tree for 125 of
them. `conformance.test.ts` now checks the first three rows on every corpus
case.

**The composer's wire format, 2026-10-20.** The CodeMirror composer was
driven through 26 typed messages before it was deleted
(`composer.corpus.ts`). The new composer sends the same bytes for 24. Both
differences were intended: a line after a list gets a blank line before it,
and a list started with `*` is written with `-`.

## Failure classes found

- **A markdown round trip through a tree editor changes text without an
  error.** Tag-like text outside the schema was deleted (3.31.4 keeps it as
  literal text). `&` came back as `&amp;`. List nesting changed, an indented
  paragraph became a code fence, and ordered lists were renumbered. A page
  nobody edited was rewritten on open. A node with no markdown handler
  serializes to an empty string.
- **ProseMirror's HTML parser changes input it cannot represent.** A
  `<time>` loses its attribute, an `<img>` with no `src` becomes an image
  with no source, and a script link is dropped. The model's writes are
  parsed in Rust alone, which names the tag or attribute it refuses.
- **A self-closed custom element swallows what follows.** HTML ignores the
  slash in `<virtues-site …/>`, so the element stays open. A model will
  write it; `ingest.rs` scans for it (`self_closed`).
- **An old client deletes what it cannot read.** Tiptap's binding cannot
  build an unknown node, and its error path removes the Yjs element for
  every client. Phones carry a bundled web app that updates on its own
  schedule. The guard is the contract version on the page socket
  (`?contract=N`, close code 4426), pinned by `skew.test.ts`. Measure again
  before relaxing it.
- **Yjs XML attributes carry their JSON type.** yrs 0.18 wrote only
  strings, so a heading at level `"2"` matched no render rule and the editor
  threw (`string-attrs.test.ts`).
- **A write by block id with no read base overwrites the block.**
  Find/replace is safe because the text it looks for must still be there,
  except an empty `find`, which replaces a markdown page unchecked. A block
  edit must name its base (`check_ops`).
- **Tiptap defaults lose content.** Its code mark excludes every other
  mark, so bold code loses one; the contract sets `"excludes": "code"`. Its
  mark rule read `2 * 3 *` as emphasis; ours reads delimiters as CommonMark
  does (`flanking` in `schema.ts`).
- **A reader that decodes `yjs_state` as Y.Text sees a tree page as
  empty.** Publishing did until it was ported. Every text path in
  `server/yjs.rs` routes on `app_pages.format`.
- **Two lists of one kind side by side look like one and export as two**
  (`continuesList` in `markdown.ts`).
- **A widget needs a print rendering.** A chart built from `div`s printed
  blank in Chromium; the same chart as SVG printed.

## What shipped

Eight slices, 2026-10-07 to 2026-10-13: the crate, the conformance corpus
and the contract on the page socket; the server routing on
`app_pages.format` (migration 0048); `DocumentEditor.svelte`; the model's
tools (`get_page_content`, `edit_page`, read bases in
`app_page_read_bases`); widgets; the move of user pages
(`virtues pages convert`, "Before blocks" and "Moved to blocks" in History);
articles (contract 2, migration 0051); and the deletion of the CodeMirror
page editor. `api_version.rs` rows 2 to 4 list the wire changes. The
contract has since reached version 4.

Markdown pages still exist: a page that could not move, an article nobody
has opened, a server with a switch off. So the server keeps its Y.Text page
paths, the find/replace form of `edit_page` and of `virtues page edit`, and
`format = 'markdown'`. The app opens such a page read only.

## Still open

- **No device run.** As of the editor audit of 2026-10-20, nobody had
  tested a physical iPhone in the Tauri web view (dictation, selection
  handles, IME composition while the model edits the same block, long-press
  menus, a widget's controls by touch), two devices on one page while the
  model writes, a page of thousands of blocks on a phone, or pastes from the
  real Google Docs, Notion and Slack apps. The audit drove the editor by
  hand in a desktop browser against Linear docs and added a test for each
  fix.
- **No model measurement.** The gate also asked for fixed edit tasks against
  the production chat models, counting refusals, recoveries and wrong
  edits. It was not run.
- **Pages left in markdown.** The server logs why a page could not move.
  Whether to move it anyway, losing what the move reports, is undecided.
- **The server's markdown paths** can go once every page is a tree,
  together with the 4409 close an older app's markdown binding gets.
- The converter's `regex` was a quarter of its WebAssembly module in
  October 2026; a small content-match automaton would save about 85 KB gzip.
- `revise_ops`'s similarity threshold (`SIMILAR`, 0.5) is unmeasured, and
  `escape_md` escapes more characters than it must.

## Parity with the CodeMirror editor

`access.test.ts` reads this section and checks these phrases, so change both
together. A block page kept every feature of the CodeMirror page editor
except the last three rows.

| CodeMirror page | Block page |
|---|---|
| Task lists, slash commands, list nesting, moving and copying lines | Kept: `commands.ts` |
| Find with replace, replace all, match case, regexp, whole word | Kept: `find.ts`, `FindBar` |
| Table menus: add, delete, align, drag rows and columns | Kept: `tables.ts`, `TableMenu`; rows and columns move from the menu |
| Enter in a table moves to the cell below | Kept: `TableKeys` in `tables.ts` |
| Backspace at a heading's start makes it text | Kept: `HeadingBackspace` in `commands.ts` |
| Typed `![name](url)` draws what its address is: an image, audio, a video, a file | Kept: the input rule in `page-bases.ts` |
| Copy: a selection is its markdown | Kept: `clipboardText` in `markdown.ts` |
| Ask AI, a code block included | Kept: `treeAiSession.ts` |
| The drawn caret (`caret.ts`) | Kept: `drawnCaret`, on pages and in the composer |
| Code blocks, links and refs, media, focus mode, long-press menus, undo | Kept: `lib/document/` |
| Raw markdown editing | **Replaced** by the read-only View as markdown (`MarkdownView.svelte`) |
| CriticMarkup comments (`{>>note<<}`) | **Cut**: the contract has no comment mark |
| Live preview, render mode, widget height, mouse freeze, list renumber, empty-mark tidy | **Cut**: no meaning on a tree, which ProseMirror renders |
