# The shell: what is left

**Status:** the shell was built on `wave` on 2026-12-11 in six slices, and
[design.md](../build/design.md) describes it under The shell. This page
keeps only what is not settled: two choices the plan made that were not
built, two places where the code differs from the owner's decisions, the
Round 5 frames the owner has not confirmed, and what is not drawn. The
design is the "Shell, Linear style" canvas:
<https://claude.ai/artifact/94s53B3ng2UNfYdyaFGAYM#play-R5-NewChat>. The
canvas is private to the owner. Delete this page when the owner has settled
these.

## What each persona gets

- **Narrative seeker:** a chat or a page can be filed in a project from its
  name in the header, now that the main view has no tab to drag.
- **Quantified self:** a chart's page dragged onto the composer says what it
  will mention before you let go.
- **Tech prosumer:** the browser reads as the window's own tab, set apart
  from the item's tabs, and the sidebar steps back while the New menu is
  open.
- **Recovery** and **Data sovereign:** no change.

## Not built

The plan made these choices without asking the owner, and the six slices
did not build them.

- **A temporary chat asks before you leave it.** Today it stays in the main
  view's history and stays mounted (`mustStayMounted` in `keepAlive.ts`), so
  Back returns to it, and nothing asks when you leave it.
- **The main header's name can be dragged**, as a tab could, to file the
  item in a project or mention it in a composer. Round 5 draws it
  (`R5-Drag-Project`): the name dims while it is lifted, a small pill with
  the item's icon and name follows the pointer, and the project row under
  it takes the accent tint and an accent outline. A side tab can already be
  dragged onto a project row or a composer (`dndManager.svelte.ts`).

## Where the code differs from the decisions

- The decisions leave glass on the ∴. The ∴ never had glass of its own: it
  stood on the sidebar's glass, which is gone, so it has none. Glass is on
  the selected side tab, which the decisions do not mention.
- The decisions make the Inbox plain. The Inbox still draws the picture
  behind its empty list (`InboxView`).

## Drawn in Round 5, not yet confirmed

Round 5 of the canvas draws what Round 4 left out, and the owner has not
confirmed its choices. Where the code does what a frame draws, it was built
from the frame.

- **The new chat with the picture** (`R5-NewChat`, `R5-NewChat-Light`):
  built as drawn.
- **The New menu** (`R5-NewMenu`): built under the New icon, as wide as the
  sidebar's rows, with Chat, Page, Task and Project. Not built: the rest of
  the sidebar dims while it is open.
- **The side pane's toolbar** (`R5-PaneToolbar`): built as drawn, a row
  under the strip with Back and Forward, the status, and Pin and More, and
  no name.
- **The browser in the side pane** (`R5-Browser`, `R5-Browser-Garden`):
  built: the window's one browser tab stands first in the strip under every
  item. Not built: the short divider before the item's tabs, the item's
  tabs shrinking to icons while the browser tab is active (today they
  shrink only when the strip is crowded), and the browser's address row in
  place of the side toolbar (today the browser view draws its own toolbar
  under the side toolbar).
- **Dragging the header's name onto a project** (`R5-Drag-Project`): not
  built, as above.
- **Dragging a side tab onto the composer** (`R5-Drag-Composer`): built:
  the drop adds an @-mention, and the composer's edge takes the accent color
  while the tab is over it. Not built: the placeholder that names the item,
  "Drop to mention" and its name.

## Not drawn

- The server menu and the search palette over the new shell. They keep
  their look. The server menu opens from the ∴ and the name in the
  sidebar's top row, and search from the top row's Search icon or the side
  strip's +.
- The phone. Its drawer shell stays as it is.
