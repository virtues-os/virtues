# Block pages: the document contract and its editor

A block page's text is a Yjs XML tree under one contract,
[`crates/virtues-document/contract.json`](../../crates/virtues-document/contract.json).
The Rust crate reads it to check every write and to render HTML and
markdown. The browser builds its Tiptap schema from the same file
([`apps/web/src/lib/document/schema.ts`](../../apps/web/src/lib/document/schema.ts)).
The decisions, what was built and what is left are in
[record/document-contract.md](../record/document-contract.md#decisions-by-date).

Paths below are under `apps/web/src/` (`lib/`, `components/`) or
`virtues-core/src/` unless they name a crate.

## One editor, two formats on the server

`app_pages.format` says how the server stores a page.

| Format | Document | In the app |
|---|---|---|
| `tree` | XML tree in the `doc` fragment, stamped `meta.contract` | Tiptap (`components/pages/DocumentEditor.svelte`), bound by `createTreeDocument` (`lib/yjs/document.ts`) at the version in `contract.json`; IndexedDB `tree-<id>.<lineage>` |
| `markdown` | markdown in a Y.Text (`content`), until the server moves the page | read only: the server's markdown in `MarkdownView`, with "Your server couldn't move this page from markdown to blocks" (`MARKDOWN_READ_ONLY` in `components/views/pageDocument.ts`). No socket, no copy on the device, no Restore in History |

- **Block pages are the default.** Two kill switches are on unless set to
  `0` (`pages::on_unless_zero`): `VIRTUES_TREE_PAGES` (new user pages are
  blocks, and anything moves to blocks at all) and `VIRTUES_CONVERT_PAGES`
  (user pages move at startup and as they are opened).
- **A markdown user page moves as the app opens it.** `GET /api/pages/:id`
  runs the move first (`page_convert::convert_on_open`). A page that cannot
  move stays markdown, is logged with the reason, is tried again at its next
  open, and opens read only.
- **The app has no markdown editor.** The server still stores markdown
  pages, edits them for the model, the CLI and the writers, and binds the
  Y.Text for an older app that sends `contract=0`.
- **The app's floor** is `MIN_BOX_API` in `lib/boxApi.ts`. Below it the app
  shows "Your server needs an update".

The binding sits on `lib/yjs/socket.ts`. The server's sync is authoritative,
and this device's copy stands in only when the binding may read it.

- **A page's stamp only rises.** A server write raises it to the server's
  contract. A client's change to a page stamped below the client's contract
  raises it to the client's first (`PageDoc::raise_for_writer`), because an
  older client's binding deletes what its schema cannot read. Every socket
  bound below the new stamp is closed with 4426 before anything is relayed
  to it.
- **A client above its server's contract opens every block page read only**
  and says the server needs an update (`TREE_CONTRACT > boxContract` in
  `lib/yjs/document.ts`; the server binds that socket read only too).
- **A release that raises the contract reaches servers before the apps that
  carry it**, since a phone or a Mac updates itself ahead of its server.

## Rules the editor keeps

- **Opening a page writes nothing.** No extension rewrites what it is
  given: no `TrailingNode`, no `appendTransaction` that normalizes. A click
  below a final table, image or skill adds a paragraph as the person's own
  edit. `editor.test.ts` counts updates on mount, resize, blur and
  reconnect.
- **Never bind an empty fragment.** Tiptap writes its empty paragraph into
  an empty shared document. `createTreeDocument` never reports synced on an
  empty tree, and the server always writes at least one block.
- **Ids arrive with remote changes.** UniqueID skips transactions from the
  shared document (`isChangeOrigin`), or every client rewrites ids.
- **Anything transient is a decoration, never a node:** find matches, focus
  dimming, Shiki colors (`code.ts`), the assistant's caret, trail and flash
  (`presence.ts`). None reaches the shared document.
- **Nothing waits between the person's action and the page.** A paste, a
  drop and files given change the page once, in the person's edit, as an
  undo step of its own (`ownUndoStep` in `history.ts`). No result of a wait
  is written at a place reserved for it. Undo is plain y-undo.
- **A place reserved while a person chooses is an anchor** (`anchor.ts`),
  never a number: the link panel and menu, the skill list, the mention
  picker, the file dialog, the inline writer. Another device's edit arrives
  as one step over the whole document, which collapses a mapped position.
  An open `/` or `@` is placed again from the caret (`triggers.ts`). What
  acts on a link or a selection checks it still reads as it did, and leaves
  it alone if not.
- **The editor keeps what the binding drops** (`KeptThroughOthersEdits`):
  selected table cells and a gap cursor are placed again from anchors taken
  before the edit, and a mark turned on at the caret stays on.
- **A moved block is the same block.** ⌥↑, ⌥↓ (`moveBlock`) and a drop from
  the grip (`drag-handle.ts`, `moveUnitTo`) take it out and put it back as
  one undo step. It keeps its id, and an edit another device makes meanwhile
  is lost with the move so that it cannot land in a neighbor. Lists a move
  leaves side by side are joined. The grip shows only with a pointer that
  hovers.
- **What a link to a file draws** (image, audio, video or file card) is
  `kindOfLink` (`media-kind.ts`) everywhere in the app, and the server's
  converter reads the same cases (`media-kinds.json`).
- **Markdown copied out is written in TypeScript** (`markdown.ts`), rule for
  rule with the crate's `render::markdown` and checked for the same bytes by
  the conformance corpus. A chat message differs only in its text, which is
  written as typed.

### Numbered lists

- An item whose number is not one past the item before it (the list's
  `start`, for the first) carries its own `value` on `listItem`, and the
  items after it count on from it. A bullet list numbers nothing.
- Read from HTML, a list starts at its first item's number, and an item
  keeps a value only where it departs from the count (`count_items` in
  `ingest.rs`; `itemNumber` and `listStart` in `schema.ts`). A page's own
  tree keeps what it has.
- Enter starts an item that counts on. A paste that splits a list starts the
  second part at its first item's number. A typed `N. ` under a list joins
  it only when `N` is its next number (`CountingOrderedList`).
- The markdown export writes every item's number and the converter reads
  each back (`item_number` in `migrate.rs`). A lazily numbered list (`1.`
  `1.` `1.`) counts on from the first, as CommonMark reads it
  (`lazily_numbered`); a page moved from the markdown editor keeps such a
  list as typed.
- Two lists of one kind side by side are one list to markdown, so the export
  writes the second with the other marker (`*` for `-`, `)` for `.`;
  `continues_list` in `render.rs`, `continuesList` in `markdown.ts`).

### Paste and drop

- **Markdown goes through the crate's converter, in the page**
  (`converter.ts`): `convert_for_editor`, compiled to WebAssembly from the
  workspace's own source (`crates/virtues-document-wasm`, built by
  `scripts/build-converter.mjs`, never committed) and called synchronously.
  There is no second markdown parser in TypeScript. `converter.test.ts`
  checks the module against the native build byte for byte.
- The editor mounts once the module has loaded, failed or taken three
  seconds (`converterSettled`). Without it, markdown pastes as its text and
  the person is told once.
- **A writer's markdown takes suggestions in as accepted**
  (`parse_written_markdown`). A suggestion is made in the page, never
  brought into it.
- **A paste keeps every word** (`parse_pasted_markdown`). A raw tag that is
  no HTML (`<Login/>`, `Vec<String>`), HTML whose words the page would lose
  (a comment, `<script>`, `<details>`; `ingest::keeps_its_words`) and
  CriticMarkup stay text. Each line stays a line. A link reference
  definition stays its line and its links still resolve. A table is as wide
  as its widest row (`tables_widened`). An opening `---`, a line and `---`
  is a rule and text, never front matter.
- **Limits.** Past `EDITOR_MAX_BYTES` (256 KiB), or more nodes than a page
  may have, a paste goes in as text. A paste or drop that would take the
  page past `MAX_NODES` or `MAX_DEPTH`, files given included, is refused and
  the person is told (`pastPageLimit` in `paste.ts`).
- **Shift-paste** is the text as written, a paragraph a line.
- **Plain text becomes markdown only on a block's sign at the start of a
  line** (heading, list, quote, fence, table row), and only when no line
  reads as code (`readsAsCode` in `code-text.ts`). This stops a shell
  comment's `# ` becoming a heading, a diff's `-` lines becoming bullets and
  `__init__` becoming bold. Code inside a fence or indented in a list item
  is the markdown's own, and a line that opens like a command but ends as a
  sentence is prose.
- **Inline marks** are read by the editor's paste rules as CommonMark reads
  emphasis (`a == b` and `2 * 3 * 4` stay text), on plain text only and
  never in inline code.
- **A code editor's HTML** pastes as its text. With VS Code's own data, a
  markdown file's text is converted and another language's is a code block.
  Word's `mso-list` paragraphs become lists (`wordLists`).
- **A drop is read as the same data pasted.** The plain-text rules never run
  on dropped HTML, and no rule runs on a block dragged from another page.
- **A paste lands as whole blocks** (`placeConverted`). One paragraph joins
  the text at the caret. Anything else splits the paragraph and steps out of
  the lists around it, so a pasted heading never merges into its line.

### Files given to a page

The editor writes the block (`addFiles` in `media.ts`). The upload belongs
to the app (`uploads.ts`): it outlives the page, retries, and writes nothing
to any page.

- **A file's block has its final address from the start:** `/drive/<id>`
  with an id made in the browser (`mintFileId`), so markdown, copies,
  versions and publishing carry the address the file will have. A file with
  no extension is named one from its type, since markdown reads a Drive
  file's kind from its name.
- **The server stores the file under that id** (`POST /api/media/upload`,
  `media::store_page_file`), refuses an id another file has, and reports how
  each file stands (`GET /api/media/uploads?ids=`): stored, arriving,
  stopped with the reason and whether it was a refusal, or missing.
- **Each file is announced before its bytes** (`POST /api/media/uploads`,
  `media::page_file_announced`), and at most three are sent at once. A
  browser queues requests beyond its connections where the server cannot see
  them, and other devices would take such a file for one never sent.
- **What a request says of a file counts only while it is the latest to
  begin for its id** (`PageFileUpload`), so a file sent again during a
  network change reads as arriving.
- **A stalled upload is stopped.** Nothing received for `STALLED_AFTER` (two
  minutes) stops it, and a dropped request stops it at once. A stop reads as
  missing after `FAILED_KEPT`.
- **A full disk is a 507, never a refusal.** Room is checked once, after the
  file already at the address is looked for (`drive::store_system_file`), so
  a retry of a file stored before its answer was lost is answered stored.
- **Retries.** A failure short of a refusal is tried again after 2, 8, 30
  and 60 seconds, then every few minutes while the app is open, and at once
  when the device is back online or a page's socket reconnects
  (`serverBack`). A refused file is never sent again.
- **`MediaNode` draws the state:** the picture while it uploads here,
  "uploading on another device" elsewhere, and Try again here after a
  failure. Elsewhere a stop short of a refusal says the sending device may
  send it again, with no Remove, for `SENDER_TRIES_FOR_MS`, then "didn't
  finish uploading". Only a stored or refused file ends the asking.
- **A file that does not load** asks the server once it fails, and is drawn
  again once when stored. One that still does not load is one the browser
  cannot draw, and stays a card.
- **A file whose bytes have not reached the server is at stake**
  (`uploadsAtStake`). The app asks before it closes. Every reload goes
  through `lib/reload.ts`: a reload the person asks for waits, says why and
  offers to go anyway, and the app reloads itself only while nothing is at
  stake (`tauri/quietReload.ts`).
- **Quitting the desktop app is not delayed.** Delaying it needs a runtime
  patch to the windowing library's app delegate for every Mac user, for a
  case the person can recover from with Try again.
- **The Share sheet does not share a page whose image is still on its way**
  from this device (`imagesOnTheirWay`).
- **A block that leaves every page open here** may still be in a page this
  device does not show. Its file stays at stake until the server says no
  page names it (`GET /api/media/uploads/named`,
  `media::page_files_named`). Then it is let go until the block is back
  (redo, a paste), which sends it again (`followFileBlocks`,
  `uploadBlocksLeft`, `uploadBlocksBack`). A block turned into a link to its
  address still counts as naming the file (`filesNamedIn`).
- **`sendPageFile` takes a 2xx only for the file stored at the id it sent.**
  A server below API version 4 stores the bytes under its own id.

## The model's edits

- **A table's rows carry ids** (`tableRow`). A row is added, replaced or
  deleted by id, and a long table opens by its rows. A `<tr>` is read in
  table context, a table part written where a block goes is refused, and a
  row edit that leaves the table no grid is refused.
- **A page has at most `MAX_NODES` nodes**, every text run counted, because
  each keystroke's check reads the whole page. Ingest, an edit, an append
  and an editor's update are each refused past it. The socket's check runs
  off the async workers.
- **A base serves the turn that made it.** Later turns see a tool result cut
  down (`compaction::REPLAYED_TOOL_BYTES`) while a base would still let an
  edit write over all a read showed. A base carries its turn's tag
  (`<hash>.<tag>`, `page_reads::serves_turn`), and a later turn's replace or
  delete with it is refused until that turn reads again or takes the open
  page's base. Callers outside a turn, such as the CLI, take any base.
- **The server's own tree keeps its text as typed.** A version put back goes
  through HTML read as the page's own tree (`parse_own_blocks`,
  `parse_own_slice`), which keeps spaces, tabs and line ends. A model's
  replace keeps the typed spaces wherever its text matches the read
  (`keep_typed_space` in `ops.rs`).
- **A refusal names only what does not fit** (`misfit` in `ops.rs`), so it
  fits in a tool result on a page of thousands of blocks.
- **An update that waits on items the page lacks is refused**
  (`check_update`). The socket asks its client to sync once per state of the
  page (`Asking` in `server/yjs.rs`). A saved tree with content the contract
  refuses is put back inside it when the page is opened
  (`put_back_in_contract`).

### A batch takes only what reads showed

A read's text and what its base learns come from one value
(`virtues_document::Shown`). The base stores each block as last shown
(`Seen`): its attributes and text, a stub for each block inside it, which of
those no read showed, and whether it was shown as HTML or only as markdown.
A batch with a base is checked by what it does to the page, before against
after (`check_ops`, and again inside `apply_ops`):

- **A block it takes off was shown as it stands.** Taken with a block around
  it, it was shown inside that block or deleted by name. A block moved there
  since is not taken on a read that showed it elsewhere or only counted it.
- **A block it writes over was shown as it stands, as HTML,** or is a text
  block merged with a change made since. An attribute both sides changed is
  refused.
- **A block listed as too long for any read** goes only by an op deleting
  it, while it hashes as listed, never with a block around it.
- **A block shown only as markdown** may be written back as what its
  markdown reads as (a mention as a link, media as an image, a callout as a
  quote; `FromMarkdown` in `ops.rs`).
- **A block written back by the id of one deleted since the read is
  refused.**
- **What a removal leaves its parent unable to hold is checked at the
  batch's end,** so ops may arrive in any order.

So a list read in part can be replaced or deleted only once reads have shown
all of it.

Refusals (`refusal_of`):

- A refusal shows the blocks it is about when they fit, and says where to
  read on when they do not.
- A block whose op was refused for something other than the block (its HTML,
  the batch's shape) is neither shown nor learned (`to_rewrite`), so the
  retry merges with a person's change as the first try would have.
- An op that passed, on a changed block that a refused op's problem is
  about, is refused with it and written again from what is shown.
- A refusal that waits only on reads says so (`read_first`), and the turn's
  guard does not count it toward closing `edit_page` (`agent/guard.rs`).
- An `ids` read shows a block with the way to it and never leaves a block
  that fits a read unread.
- An edit's base stores what it wrote, as written (`Seen::advance`).

`tools/page_editor_unseen_tests.rs` runs random pages, reads and edits
against these rules and fails on any refusal that a model doing what the
refusal says cannot get past.

## Adding a widget

A widget is a node in the contract that the editor draws itself. Each needs
all five, in one change:

1. **A contract entry** in `contract.json`: group, `atom`, `id`, attributes
   with their types and HTML names, the tag. Custom elements are never
   self-closed; ingest refuses `<virtues-x/>`. Raise the contract version if
   documents written under the current one have shipped.
2. **A node view**: a Svelte component in `components/pages/nodes/`, wired
   in `lib/document/views.ts` through `svelteNodeView` (an atom) or
   `svelteContentNodeView` (a block with editable content). It writes the
   document only through `view.setAttrs`, in answer to the person, never on
   mount. A widget that costs a frame or a request mounts lazily
   (`{ lazy: true }`). Its menu opens on right-click and on a long press
   (`onContextGesture`), since iOS fires no `contextmenu`.
3. **A markdown export arm** in the crate's `render.rs`: what the `content`
   column, search and embeddings read for it.
4. **Conformance cases** in `crates/virtues-document/tests/corpus/cases.json`,
   so `conformance.test.ts` proves Rust and Tiptap read and write it alike.
5. **A print rule** in the component's `@media print`.

## Page checkboxes

Task lists are page content: `taskList` and `taskItem` in the contract, and
the To-do command, which `/task`, `todo`, `checkbox` and `check` find; typed
`- [ ] ` makes one too. Checking a box writes the item's `checked` and
leaves the focus where it was (`QuietTaskItem` in `schema.ts`), because
focusing the editor raises a phone's keyboard. Keys pressed on a focused box
belong to the box, and ⌘Enter ticks the to-do the caret is in (`TodoKeys` in
`commands.ts`).

## Moving pages to blocks

Three things move markdown user pages to blocks (`api/page_convert.rs`):
`virtues pages convert --dry-run | --apply`, the server's startup unless
`VIRTUES_CONVERT_PAGES=0`, and opening a page. With `--articles`, and at
startup with `VIRTUES_CONVERT_ARTICLES=1`, the run moves articles instead
([Articles](#articles)). Nothing moves while `VIRTUES_TREE_PAGES=0`.

- **The CLI runs as the `virtues` service user**
  (`cli::types::RUNS_AS_SERVICE_USER`).
- **`--dry-run` runs in the CLI's process** against `DATABASE_URL` and
  writes no page, so it can run on a copy.
- **`--apply` runs in the server** through the console door (`POST
  /api/console/pages/convert`), since only the server has the pages' live
  docs and queued saves. The request names the database by its name and
  when its Postgres started (`page_convert::DatabaseIdentity`). A server
  serving another database, or a request naming none, moves nothing.
- **What moves:** `kind = 'page'` in markdown. An article (`kind =
  'article'`, or any page a `wiki_articles` row owns) moves only in a run
  over articles. A page in the trash is reported and left, since History
  takes no version of it.

Each page, in its write turn:

1. Its queued save is written (`YjsState::save_page_now`).
2. The row is read, converted and checked (`block_move::convert`, the one
   conversion every move makes) as its markdown editor showed it
   (`migrate::measure_as` with `Dialect::Page`). Raw HTML and comments stay
   text, each line of a paragraph stays a line, an escape is what was typed,
   and an ordered list keeps each item's written number. What blocks cannot
   carry (a run of spaces, a table row's extra cells, a NUL) is noted. The
   result is checked against the source for every raw run of HTML and every
   address.
3. The page as it was is kept as "Before blocks"
   (`pages::keep_before_blocks`), a version never pruned and always listed.
4. The flip (`YjsState::move_to_tree`), then a version "Moved to blocks".

- **The flip** takes the write lock of the page's doc, refuses a doc with
  typing the database lacks and a row written since the read
  (`updated_at`), and writes state, export, `format` and a fresh
  `tree_lineage` in one transaction (`yjs::move_row`). The `set_updated_at`
  trigger keeps `updated_at` on a change of format (migration 0051), so the
  page keeps its place in every list. The statement waits at most 5 s
  (`lock_timeout`). The markdown doc is retired: its sockets close with
  4409, a waiting keystroke is refused, and an append that had the doc in
  hand (`append_markdown`) is written to the blocks instead.
- **A page that fails stays markdown**, reported with the reason: markdown
  the converter refuses, a saved state that does not read, blocks that would
  lose a character, a pending suggestion the blocks cannot carry, or a page
  that changed between read and flip three times running. Nothing is written
  for it except the restore point of a flip that then failed. The restore
  point cut for a flip that found the page changed is dropped
  (`pages::drop_before_blocks`).
- **A run is idempotent and resumable.** Only markdown pages are read, and a
  restore point the latest version already has is not cut again.
- **Suggestions.** Pending CriticMarkup proposals become suggestion marks;
  comments and substitutions stay text, noted. A proposal around a mention,
  an image or a line break cannot be covered by marks, so the page stays
  markdown until its owner accepts or rejects it (`critic_markup` in
  `migrate.rs`).
- **The report** is a JSON file per run and kind
  (`<started>-<run>-<pages|articles>.json`) under `page-conversion/` in the
  state root (`paths::data_dir`; `VIRTUES_PAGE_CONVERSION_DIR` overrides it,
  and a dev checkout uses `data/page-conversion/`). The log has a line for
  each page with notes or a failure.

After the move:

- An older app's markdown binding (`contract=0`) that meets a tree is closed
  with 4409, "converted, open it again". An app that sends no contract gets
  4426.
- **A device's unsent typing is kept.** The device's old `v2-<id>` copy is
  never bound to the tree. The first time a device opens the page as blocks
  it sends that copy (`lib/yjs/keptCopy.ts`, `POST
  /api/pages/:id/device-copy`). The server merges it over "Before blocks"
  and keeps what it adds as the version "Typed on a device before the move
  to blocks" (`pages::keep_device_copy`). The person is told, and the copy
  is deleted from the device.
- **A version from before the move, put back,** is converted and checked as
  the move checks a page, and History shows its notes
  (`pages::restore_version`, `VersionHistoryPanel.svelte`).
- **A version of an article put back is its owner's edit**
  (`wiki_articles.last_human_edit_at`), so its writers wait before revising
  it.

## Articles

Articles are the pages your server writes: day pages
(`api/day_article.rs`), wiki articles, years, objects, chapters and the life
page, each owned by a `wiki_articles` row (`kind = 'article'`). They become
block pages behind `VIRTUES_TREE_ARTICLES=1`, with block pages on
(`block_move::tree_articles_enabled`). The switch gates the move only: an
article that is already blocks opens, edits and saves with it off.

**Article syntax** is read only for an article (`Dialect::Article`,
`virtues_document::parse_article_markdown`). On a user page or a paste,
`[^1]` and `⟦` stay what was typed.

| Markdown | Node | Export |
|---|---|---|
| `[^ev-1]` after a sentence, with `[^ev-1]: …` at the end | `footnote`, an inline atom with its `label` and its definition's first paragraph as `note` | `[^label]` where it stands; after the last block, one `[^label]: note` line per label in the order first cited. A label carrying a second note is written under the next free label of its kind (`footnotes_as_exported`, `footnotesApart`), so every sentence's source is written |
| a ```` ```figure ```` fence of `key: value` lines | `figure`, a block atom: `kind` (quote, thread, route, picture) and `text`, `who`, `ref`, `refs`, `src`, `caption`, `style`, `time` | the fence, one line per set attribute in contract order |
| `⟦…⟧` in one run of text | the `veil` mark, innermost | `⟦…⟧` inside every other delimiter |

- A definition no sentence cites is left out, noted and counted, when its
  label is `ev-` or `cx-` and digits. Any other stays a paragraph where it
  stood.
- A reference with no definition is a footnote with no note.
- A fence that is not a figure (an unknown key, a kind outside the enum)
  stays a code block and exports the same fence. An unpaired bracket stays
  text.
- What the readers drew as text stays text, by the paste rules above.

**Writers keep writing markdown.** `YjsState::draft` converts a writer's
markdown for the page's document and `write_draft` writes it: a Y.Text diff
on a markdown page, block edits on a block page
(`virtues_document::revise_ops`).

- **A block the markdown shows as it stands is left alone,** whatever it
  carries that markdown cannot show. One a writer changed a little is
  written in place and keeps its id. Inside a changed list, table or quote
  the same applies child by child (`diff::revised`).
- **Where a table's rows and its markdown do not line up,** the table is
  written as the markdown reads, and stays a grid.
- **A block is compared as the export shows it,** and where that differs, as
  that markdown reads back, so whitespace the export cannot carry is no
  change. An empty paragraph is left where it is.
- **The owner's pending suggestions are theirs.** The export carries them to
  the writer as CriticMarkup. A block that shows one unchanged keeps it; any
  other suggestion in the markdown is the writer's and comes in accepted
  (`parse_draft`). A write that would replace or delete a block with a
  pending suggestion is refused with nothing written (`suggestions_taken`).
- **A writer's edition (`wiki_articles.machine_text`) is the page's
  export,** and every "has the owner changed it?" compares both sides as
  this server writes them (`block_move::as_compared`), so a release that
  escapes differently does not make every article its owner's.

The wiki editor's side is in [wiki-maintainer.md](wiki-maintainer.md).

**An article moves when it is first opened.** When the server first builds
an unopened article's document (`DocCache::get_or_create`: a socket, a
`GET`, a chat or CLI read, or a writer), it moves it
(`block_move::first_open`): convert and check, keep "Before blocks", flip
the row with a fresh lineage and the rebased edition in one transaction, and
version "Moved to blocks". Neither version is an edit in History's article
feed (`pages::is_move_version`). An article kept back opens as markdown and
is not converted again until it changes, except one kept back by a database
or converter failure (`block_move::Unrebased::ForNow`), which is tried at
its next open.

**What holds an article back,** at first open and in a run:

- what holds a user page back: text or an address lost, or a pending
  suggestion around a source, a mention, a line break or an image
  (`ArticleCounts::suggestions_over_nodes`);
- its syntax read otherwise (`ArticleCounts::holds`): a reference that is no
  footnote, a definition that is neither a note nor an orphan, a figure that
  is neither a figure nor its fence, a definition running onto a second
  line, or a label defined twice;
- its edition: the writers' last edition does not convert, or a sentence of
  the owner's has no place in the export (`block_move::rebase`);
- a note beside one of its sentences (migration 0046's anchor) that would
  lose its place (`block_move::anchors_lost`). Sentences are split and read
  as the day page does (`block_move::day_sentences`,
  `block_move::plain_sentence`, checked against `dayNotes.plainSentence` by
  `lib/wiki/plain-sentences.json`).

A ref written either way (`[@Nick](/person/id)`, `![@Nick](/person/id)`) is
one mention, exported as the link. Every reader draws the name without the
`@`.

**The run over articles** is `virtues pages convert --articles`. It reads
every markdown article, oldest first, and moves the opened ones; an unopened
one is measured and reported "converts when opened". A dry run measures the
trash too. Each report entry carries `article`: where its edition went
(`kept`, `rebased`, `none`), whether it read as its writers left it before
and after (they must agree), the owner's sentences kept, the notes placed,
and what the export changed by kind.

**The dry run on a copy of a server's database** is the only step that
touches one. Run `virtues pages convert --dry-run --articles --json --texts
<dir>` against the copy, then `DAY_ARTICLE_TEXTS=<dir> pnpm vitest run
src/lib/wiki/dryrun.readers.test.ts`, which fails on any day page its
readers read differently as its export and names files and kinds, never
words. Drop the copy and the folder afterwards. Only counts leave them, and
no count goes into a tracked file.

**The readers read the export.** Once an article moves, `content` is the
export: definitions last, markers bare, fences exact, veils bare, with what
would read as markup escaped (`R\&B`, `user\_name`) and a few characters as
references (`&#32;`, `&#124;`).

| Reader | Reads |
|---|---|
| the day page (`lib/wiki/dayArticle.ts`, DayInline, DayFigure) | sentences and their sources. `inlineMarkdown.tokenize` reads an escape as its character, a reference as the character it names, and a backslash ending a line as a hard break. A sentence never ends on an escaped character. A veiled phrase is looked for as the page draws it (`veilMarks`) |
| notes beside a sentence (`dayNotes.placeNotes`) | the sentence's plain words, by `tokenize`'s rules |
| ledes (`ledeSentence` in `lede.ts`), `recordWords` | escapes read |
| prompts (`day_memory::plain`, `day_article::earlier_page`, `day_picture`) | escapes and hard breaks read (`wiki_maintainer::unescape`) |
| wiki article views | Streamdown, which reads escapes; `Markdown.svelte` draws a ref's label without its `@` |
| search, embeddings, backlinks | `content`; a moved article re-indexes once |

`lib/wiki/articleExport.test.ts` tests the day page's readers against the
crate's article corpus (`crates/virtues-document/tests/corpus/articles.json`):
every page reads the same as its export.

**Sharing an article** (`api/publish_page.rs`):

- Sources are left out, since their notes name records.
- A veiled phrase leaves as its words, and stray `⟦ ⟧` are removed.
- A quote leaves as a quotation with who said it and when. The speaker is
  among the names the Share sheet lists unless it is you or unnamed.
- A picture leaves as its image and caption.
- A thread or a route figure, which is drawn from records, is left out and
  counted, as is a figure fence that never converted.
- A markdown article is converted in memory and shared by the same rules.
  One that will not convert is shared as its prose, sources and figures
  stripped.

**A device's copy of a block page is kept under its lineage**
(`app_pages.tree_lineage`, written at every tree's creation; IndexedDB
`tree-<id>.<lineage>`). A copy of an earlier document of the page, such as
one from before a backup was put back, is never merged in as a second copy.
It is sent once (`keepEarlierTreeCopies` in `keptCopy.ts`) and kept as a
version only when it has typing the page never had ("Typed on a device in an
earlier copy of this page").

## The chat composer

The composer runs on the same kernel as a block page: Tiptap with the
contract's own node and mark specs (`contractExtensions(extras, MESSAGE)`),
with no Yjs and no ids. Undo is prosemirror-history. It carries part of the
contract (`MESSAGE` in `message.ts`): paragraphs, line breaks, bullet and
numbered lists, a quote, a code block, mentions, and bold, italic, strike,
highlight, inline code and links. Headings, tables, media, skills and to-dos
are left out, so `# ` and `- [ ] ` stay text.

- **What is sent is markdown with the words as typed.** `messageMarkdown`
  writes the page export's structure and never escapes text: `snake_case`
  and `2 * 3 * 4` go as typed. A line break is a new line and paragraphs are
  a blank line apart.
- **On send** (`outgoingMessage`) the `@` comes off a mention
  (`[Label](url)`), a trailing empty list item goes, and a fence left open
  is closed.
- **A draft is that markdown** (`virtues.draft.<id>` in `localStorage`,
  `new` for an unsent chat, none for a ghost chat; `chat/state/drafts.ts`).
  It is read back as a paste (`readMessage`), and the reading is used only
  when it writes back as the same text. Otherwise the draft opens as its
  text, line for line (`textBlocks`). Opening a draft or a prefill never
  changes it.
- **Keys.** Enter sends on a desktop and breaks the line on a phone.
  Shift+Enter breaks the line: in a list it starts the next item, on an
  empty item it ends the list, and on an empty last line of a quote it ends
  the quote. Cmd+Enter or Ctrl+Enter sends from anywhere. In a code block
  Enter keeps the line's indent and Tab indents two spaces; Enter on a line
  of three backticks opens one. Tab nests a list item and otherwise moves
  focus. Shift+Tab outdents and otherwise cycles the chat's mode. Escape
  closes the ref picker, then leaves the field. There are no slash commands.
- **Typing.** A list's or a quote's sign at the start of a line starts it
  (`LineSigns`). Marks typed with delimiters follow CommonMark's flanking
  rule (`flanking`). A typed address is not made a link (`autolink` off);
  `[label](url)` typed is one.
- **`@`** opens the ref picker (`triggers.ts`). A pick replaces the `@` and
  what followed with a mention (a route) or a link, drawn by the page's
  `MentionNode`, followed by a space unless it is alone on its line.
- **Paste.** Files are attachments, and so is text past
  `PASTE_AS_FILE_THRESHOLD` (1,500 characters). In a code block text goes in
  as it is. Text that reads as markdown with no line of code is converted
  and placed as a page's paste is, when the result fits a message. Anything
  else, and a Shift-paste, goes in as text. Pasted HTML is read as its text.
  A copy out of the composer is what it would send.
- **The field.** `ChatInput.svelte` animates the box to the editor's height
  up to 200 px and scrolls past that. On a phone the editable carries
  `enterkeyhint=enter`, autocorrect and sentence capitalization on, and
  spellcheck off.

`composer.corpus.ts` lists typed messages and what is sent for each,
measured against the CodeMirror composer this one replaced on 2026-10-20
([record/document-contract.md](../record/document-contract.md#measurements)).
`composer.test.ts` tests the composer against it.

## Where things are

| File | What |
|---|---|
| `lib/document/editor.ts` | `createPageEditor`, `TreeAiDriver` |
| `lib/document/views.ts`, `nodeviews.svelte.ts` | the node views |
| `lib/document/commands.ts`, `triggers.ts` | the insert menu, `/` and `@` |
| `lib/document/find.ts`, `focus.ts`, `code.ts` | find, focus and typewriter, highlighting |
| `lib/document/paste.ts`, `media.ts`, `media-kind.ts`, `place.ts`, `links.ts`, `tables.ts` | paste, files given, what a link draws, a block put into text, links, tables |
| `lib/document/converter.ts`, `crates/virtues-document-wasm` | the markdown converter, in the page |
| `lib/document/uploads.ts`, `history.ts` | files on their way to the server; a paste or files as one undo step |
| `lib/document/markdown.ts` | the markdown export, for text copied out and a chat message |
| `lib/document/composer.ts`, `message.ts` | the chat composer and a message's part of the contract |
| `lib/document/toolbar.ts`, `gesture.ts`, `resize.ts`, `print.ts` | the selection toolbar, menus from the keyboard, size handles, printing |
| `lib/document/anchor.ts` | places that survive every device's edits |
| `lib/document/suggestions.ts`, `presence.ts` | proposals, carets and the assistant |
| `lib/document/outline.ts`, `stats.ts`, `registry.ts` | outline, counts, open editors by page |
| `lib/document/document.css` | typography from the `--md-*` tokens, the A4 page view, print |
| `components/pages/DocumentEditor.svelte` | the surface and its menus |
| `components/pages/DocumentPreview.svelte` | a version's HTML, read only |
| `components/pages/MarkdownView.svelte` | a page's markdown, read only |
| `components/views/pageDocument.ts` | how a page opens: a block page bound, a markdown page read only |
