# UI lag audit, 2026-12-01

The owner reported that the app feels slow in the Mac app: moving between
blocks with the arrow keys, typing and scrolling in pages; resizing the
sidebar flickers; switching tabs is slow; and the sidebar sometimes opens or
closes with no animation at all.

This record has three parts: what was measured, what four code audits found,
and the order to fix it in. Nothing in it was measured in the Mac app itself.
The measurements ran in the desktop app's built-in Chromium browser against
the dev server (`make dev`, Svelte in dev mode), with the browser pane hidden,
so frame timings could not be taken. The code audits read the code and did not
run it. Each cost below says which kind of evidence it rests on.

## What was measured

All numbers are JavaScript time from the event to the end of the next task
(a `MessageChannel` round trip), so they include Svelte's flush but not style,
layout or paint.

| Action | Page | Median | Slowest |
|---|---|---|---|
| Caret move (`setTextSelection`) | 11 blocks | 0.1 ms | 3 ms |
| Typing one character | 11 blocks | 0.5 ms | 3.7 ms |
| Caret move | 431 blocks (invented text) | 0.1 ms | 0.6 ms |
| Typing one character | 431 blocks | 0.7 ms | 2.1 ms |
| Sidebar toggle | | 0.7 ms | 1.2 ms |
| Tab switch | two tabs | 2.5 ms | 3.2 ms |

Forced layout after the same actions:

- after a keystroke on the 431-block page: 0.2 ms
- after a sidebar toggle: 3 to 6 ms
- after a tab switch: 5 to 11 ms, on a window with about 1,000 DOM nodes
- after changing one custom property on `<html>`: 2.4 ms (a whole-document
  restyle)

At rest the window had 557 DOM nodes, two visible `backdrop-filter` layers (the
sidebar glass, 228 × 746 px, and the ∴ glass), no running CSS animations, no
canvas, and 19 `:has()` rules among 3,608 CSS rules.

The conclusion from the numbers: script is not the main cost. Even a long page
spends about a millisecond of JavaScript per key. Tab switches and sidebar
toggles spend most of their time in style and layout, and the Mac app adds
WebKit's compositing of the glass on top, which these measurements could not
see.

### The server and the network were ruled out

During the same session the owner asked whether the server at home was
hiccuping the Mac app. It was busy: its embedding sidecar was using about
seven of eight cores to index, and a file copy was writing into the lake.
It still answered a health check in 1 to 2 ms on the box. From the Mac, which
was away from home, the path went through a Tailscale relay: 40 ms round trip
and about 80 ms per request, with no loss or spikes over 35 samples.

None of that can stall a frame. The Mac app loads its own copy of the web app,
requests go through the reach plugin's loopback proxy on its own runtime, and
the Mac shell's two background loops (the notices poll and the tray refresh)
run off the main thread. The tray refresh touches the main thread only to set
one label and icon every 10 seconds. The network makes loading slow (opening a
page, remounting a dropped tab, a chat reply); it does not make typing, the
caret, scrolling or the sidebar animation stutter.

## What the code audits found

Four read-only audits ran in parallel: rendering and compositing, main-thread
script and reactivity, the pages editor, and tab switching with the Mac shell.
Their findings are grouped here by symptom, most likely cause first.

### The sidebar opens or closes with no animation, and resizing flickers

1. **Open and close animate layout properties on about eight elements.** The
   aside's width (`UnifiedSidebar.svelte` ~211), the glass's width, height and
   top (~852), the settings row's width and bottom (~909), group-head heights
   (~826), panel padding (~1077), and the header's `left` and `padding-left`
   (`WindowHeader.svelte` ~149-171). Because the aside's width changes, the
   pane beside it and the editor or chat inside it reflow every frame.
2. **Every label fades in from `filter: blur(2px)`.** Up to 16 staggered words
   and then the rest (`UnifiedSidebar.svelte` ~795-810) each get a filter
   layer in the frame you toggle.
3. **The toggle restyles the whole document.** `data-sidebar-motion` on
   `<html>` (`sidebarState.svelte.ts` ~89) changes inherited custom properties
   (`themes.css` ~326). Measured: 2.4 ms for one root property in Chromium.
4. **A MutationObserver on the whole sidebar subtree** re-measures with two
   `getBoundingClientRect` calls on any row change (`UnifiedSidebar.svelte`
   ~266-298), which forces layout in the middle of the transition.
5. **The full-height glass is re-rasterized at a new size every frame.** Its
   recipe is blur 20px, saturate 1.8, brightness, three shadows, inset rims
   and a masked `::before` (`app.css` ~144-168, `themes.css` ~210). A backdrop
   layer that changes size each frame is the likely flicker.
6. **The Mac app runs at 120 Hz** (`frame_rate::uncap`, `main.rs` ~2415),
   which halves the time each frame has for all of the above.

If the first frame takes longer than the 240 ms transition, the transition is
over before anything paints, and the sidebar jumps. No setting that turns
transitions off was found stuck on.

### Switching tabs is slow

1. **Hidden tabs use `display: none`** (`TabContent.svelte` ~94), so showing
   one rebuilds its whole layout: a long chat transcript or a Tiptap page.
2. **`arrive` fades the whole slot from 0.4 to 1 over 200 ms** and moves it
   4 px (`arrive.ts` ~59), which puts the slot on its own layer at retina size
   and cuts the glass off from the painting while it runs.
3. **`setActiveTab` replaces the whole `panes` array** and writes
   `JSON.stringify` of the deep state proxy to `localStorage` synchronously
   (`window-shell.svelte.ts` ~400-413, ~1095). Every component that reads
   `panes` recomputes: SplitContainer copies and sorts all tabs, each slot
   scans every tab, each ActionToolbar recomputes Back and Forward, and the
   tab strip rebuilds its drag-and-drop items as new objects, so
   svelte-dnd-action removes and re-adds listeners on every row
   (`WindowTabBar.svelte` ~77, ~145, ~726).
4. **`:has()` rules anchored on the shell** re-match because `data-active`
   changes (`+layout.svelte` ~788, `themes.css` ~876-882, `SplitContainer.svelte`
   ~647-670).
5. **The oldest of four kept tabs is unmounted in the same flush**
   (`keepAlive.ts` ~24), tearing down Yjs and Tiptap in the click frame.
6. **Three seconds later** the visits store assigns a new `Map`
   (`visits.svelte.ts` ~73), Recent recomputes, and the sidebar runs a flip
   animation: a second, delayed hitch.

### Arrow keys, typing and scrolling in pages feel slow

1. **The drawn caret trails the key by design.** It renders on the next
   animation frame (`caret.ts` ~73) and then glides 105 ms for keyboard moves
   and 60 ms for typing (`caret.css`). The size transitions were removed on
   2026-12-01 in 493392e2a; the position glide remains.
2. **Every keystroke and arrow press runs two dispatches.** The Yjs sync
   plugin's `view.update` runs `updateYFragment` on every transaction,
   selection-only ones included. The collaboration caret plugin is on for
   every page and, on each selection move, sets awareness state, which
   schedules a second dispatch through `setTimeout(0)`. That second dispatch
   re-runs every plugin view.
3. **The block grip runs on every scroll frame.** `drag-handle.ts` adds a
   document-wide capture `scroll` and `mousemove` listener per mounted editor,
   hidden tabs included (~390), and `place()` costs `posAtCoords`, several
   rects, `coordsAtPos` and a `getComputedStyle` per frame (~506-555).
4. **Code highlighting fires between keys.** A 150 ms debounce (`code.ts` ~18)
   walks the doc twice and calls `getComputedStyle(document.documentElement)`
   twice per run, on pages with no code blocks as well.
5. **Link decorations are rebuilt from scratch on every edit** (`links.ts`
   ~339), instead of mapped as `find.ts` already does.
6. **The 300 ms report** (`DocumentEditor.svelte` ~213-226) counts words over
   the whole doc and assigns a new headings array each time, so the outline
   rail re-measures synchronously.
7. **Scroll handlers** run a binary search of `querySelector` probes in the
   rail (`Rail.svelte` ~99-128) and synchronous table-anchor work in the
   editor (`DocumentEditor.svelte` ~711).
8. **Typing a page title** runs `updateTab` (the tab-switch path above) and
   maps the whole pages array, which re-sorts Recent on every key
   (`PageContent.svelte` ~693-705).
9. **Focus mode,** when on, calls `getComputedStyle` up the ancestor chain and
   `scrollBy` per caret move and rebuilds a decoration per block.

### Smaller costs found along the way

- ThinkingMark redraws at 60 fps with no throttle while a chat replies, in the
  sidebar row and the tab, over the glass (`ThinkingMark.svelte` ~298).
- The Dots and ASCII backgrounds redraw a full-window canvas at 20 fps under
  the glass and pause only when the document is hidden, not on window blur
  (`DrawnField.svelte` ~52). The default lake is a still image.
- The search veil animates its blur radius across the whole window
  (`FocusVeil.svelte` ~88).
- A streamed chat token runs about six O(n) derived passes over the
  transcript, in hidden kept chat tabs too (`ChatView.svelte` ~996-1135).
- Revalidation on window focus replaces five lists wholesale
  (`revalidate.ts`), and the notes and waiting stores replace their items
  every 60 seconds without comparing.
- `SentMessageCard` ticks every 250 ms for as long as the card is mounted.
- `DayArticleBody.svelte` alternates writes and rect reads per note on every
  root resize (~390-425).

### Ruled out

The Mac window is opaque with no vibrancy; the shipped app loads a production
build; no Tauri IPC call runs on a keystroke, scroll or tab switch; view
loaders are cached; node views do not re-render per transaction; nothing
serializes the document per transaction; there is no 1-second global clock;
global listeners do constant work without layout reads.

## The order to fix it in

The first step is a recording, because the audits disagree on how much the
glass costs against the layout work, and only WebKit can say. In the Mac app,
record Timelines (JavaScript and Events, Layout and Rendering, with paint
flashing and compositing borders) for one sidebar toggle, one seam drag, one
tab switch to a long chat, ArrowDown through a page, and a trackpad scroll.
Repeat the toggle with Glass set to None and with Reduce motion on.

Then, in this order:

1. **Sidebar motion.** Animate open and close with `transform` and set the
   final width once (FLIP); drop the label blur; put the motion choice on the
   sidebar's own element instead of `<html>`; keep the glass a fixed size
   inside a clipping wrapper; skip the MutationObserver re-measure while the
   sidebar moves.
2. **Tab switching.** Hide kept tabs with `content-visibility: hidden` instead
   of `display: none` (Safari 18 and later keep their layout); drop the
   arrival fade on tab switches; set `activeTabId` in place and defer the
   state save; build the tab strip's drag items from stable objects; replace
   the shell `:has()` rules with one attribute set from script; unmount the
   oldest kept tab when idle.
3. **The editor's per-key work.** Skip the Yjs sync plugin when the document
   did not change; turn the collaboration caret on only when another client is
   present; hide the grip on scroll and listen on the editor host; cache the
   code theme and skip highlighting without code blocks; map link decorations;
   skip the headings assignment when they did not change; drop or shorten the
   caret glide for keyboard moves.
4. **The 120 Hz cap.** Test one build without `frame_rate::uncap` once 1 to 3
   are in, since the extra frames matter less when each frame is cheap.
5. **The smaller items** above, each a few lines.

## What was fixed on 2026-12-01

All on `wave`, measured in the dev app and not yet in the Mac app.

- Arrow keys and typing: one dispatch per key instead of two (c5ec93bab).
  A caret move no longer runs the Yjs sync; link decorations rescan only the
  edited block; code highlighting skips pages with no code; the block grip
  hides while scrolling; the outline updates only when a heading changes;
  the keyboard caret glide is 80 ms and snaps while a key is held (9c0f2d285).
- Sidebar motion: no label blur, and no re-measure while it moves (3a9d1f85e).
- Tab switching: `activeTabId` is set in place, the save waits 250 ms, the
  arrival fade plays only on navigation, and the tab strip reuses its drag
  items (37095f43c). Measured 0.4 to 1.4 ms of script and 1 to 2 ms of layout
  per switch.
- Smaller items: ThinkingMark paints 30 poses a second; Recent's re-sort after
  a visit waits for idle; the notes, waiting, attention, pins, pages, threads
  and chats lists keep their array when a reload brings the same data
  (`utils/sameData.ts`); a sent message's countdown clock runs only while it
  waits; drawn backgrounds draw 10 frames a second while another app has the
  focus.

- Kept tabs: hidden with `content-visibility: hidden`, `visibility: hidden`
  and `inert` instead of `display: none`, so they keep their layout; the
  shell's `:has()` rules on tab switches are replaced by a `homeShown` store;
  a tab leaving the kept set unmounts when idle (46db93734). Switching to a
  tab with 3,000 paragraphs forced 12 ms of layout, down from 31 ms.

The search
veil's blur animation stays: it is a design choice, and it runs for a few
hundred milliseconds. The streamed-token passes in `ChatView.svelte` and
`DayArticleBody.svelte`'s resize work are open.
