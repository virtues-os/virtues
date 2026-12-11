# The shell: what is left

**Status:** the shell was built on `wave` on 2026-12-11 in six slices, and
[design.md](../build/design.md) describes it under The shell. This page
keeps only what is not settled: one place where the code differs from the
owner's decisions, the Round 5 frames the owner has not confirmed, and what
is not drawn. The
design is the "Shell, Linear style" canvas:
<https://claude.ai/artifact/94s53B3ng2UNfYdyaFGAYM#play-R5-NewChat>. The
canvas is private to the owner. Delete this page when the owner has settled
these.

## What each persona gets

- **Narrative seeker:** nothing left here. Filing a chat or a page from its
  name in the header is built.
- **Quantified self:** a chart's page dragged onto the composer says what it
  will mention before you let go.
- **Tech prosumer:** the sidebar steps back while the New menu is open.
- **Recovery** and **Data sovereign:** no change.

## Where the code differs from the decisions

- The decisions leave glass on the ∴. The ∴ had glass of its own only when
  it stood alone beside the Mac app's window buttons with the sidebar
  hidden. A hidden sidebar now leaves no rail, so that ∴ is gone, and the ∴
  in the sidebar's top row stands on the flat desk with no glass. Glass is
  on the selected side tab, which the decisions do not mention. Whether the
  ∴ in the top row should get glass is the owner's call.

## Drawn in Round 5, not yet confirmed

Round 5 of the canvas draws what Round 4 left out, and the owner has not
confirmed its choices. Where the code does what a frame draws, it was built
from the frame.

- **The new chat with the picture** (`R5-NewChat`, `R5-NewChat-Light`):
  built as drawn.
- **The New menu** (`R5-NewMenu`): built as drawn, under the New icon, as
  wide as the sidebar's rows, with Chat, Page, Task and Project, and the
  rest of the sidebar steps back while it is open.
- **The side pane's toolbar** (`R5-PaneToolbar`): built as drawn, a row
  under the strip with Back and Forward, the status, and Pin and More, and
  no name.
- **The browser in the side pane** (`R5-Browser`, `R5-Browser-Garden`):
  replaced by the owner on 2026-12-11 ("Pages in Recents"). Each open web
  page becomes a main item in Recents, picked like a chat, and one that
  goes quiet moves to Earlier. The side pane keeps showing one web page
  beside a chat, for a citation or a link opened from it. Today's code
  puts the window's one browser tab first in the strip under every item
  (`browser` in `window-shell.svelte.ts`); that changes in the first slice
  of [mac-browser-plan.md](mac-browser-plan.md). The frame's divider,
  shrinking item tabs and address row will not be built.
- **Dragging the header's name onto a project** (`R5-Drag-Project`): built
  as drawn. The name dims while it is lifted, a small pill with the item's
  icon and name follows the pointer, and the project row under it takes
  the drop tint. The same drag onto a composer mentions the item.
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
