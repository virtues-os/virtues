# The shell: what is left

**Status:** the shell was built on `wave` on 2026-12-11 in six slices, and
[design.md](../build/design.md) describes it under The shell. Round 5's
frames were confirmed on 2026-12-11. This page keeps only what is not
settled: the Round 6 frames of the server menu and search palette, which
the owner has not confirmed. The design is the "Shell, Linear style"
canvas: <https://claude.ai/artifact/94s53B3ng2UNfYdyaFGAYM#play-R6-ServerMenu>.
The canvas is private to the owner. Delete this page when the owner has
settled these.

## What each persona gets

- **Narrative seeker**, **Quantified self** and **Tech prosumer:** nothing
  left here. Search opened from the side pane's + says it will open what you
  pick beside, and that is built.
- **Recovery** and **Data sovereign:** no change.

## Drawn in Round 6, not yet confirmed

Round 6 draws the server menu and the search palette over the new shell,
as the code builds them. The side pane's footer label, "Open beside", was
confirmed on 2026-12-11 and is built.

- **The server menu** (`R6-ServerMenu`, `R6-ServerMenu-Light`): as built.
  It opens under the sidebar's top row, as wide as the sidebar's rows, and
  the rest of the sidebar steps back. Your server's name and version come
  first, then Settings (⌘,), Sources and Devices, then Help.
- **Search from the top row** (`R6-Search`, `R6-Search-Light`): as built.
  The palette stands over the whole window, which blurs. Recent fills the
  left column with each row's kind, the selected row's preview fills the
  right, and the footer reads Open, Move and Close.
- **Search from the side pane's +** (`R6-Search-Side`): built as drawn.
  The same palette, and its footer reads "Open beside", because what you
  pick opens as a side tab (`SearchModal`'s footer).

## Not drawn

- The phone. Its drawer shell stays as it is.
