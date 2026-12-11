# The shell: sidebar, main view and side pane

**Status:** designed and decided 2026-12-11, nothing built. The design is the
Round 4 row of the "Shell, Linear style" canvas:
<https://claude.ai/artifact/94s53B3ng2UNfYdyaFGAYM#play-R4-Chat>. The canvas
is private to the owner. Its seven Round 4 frames link to each other: click a
sidebar row, the pane toggle or Earlier. Rounds 1 to 3 on the same canvas are
what was tried first. Build from Round 4. Round 5 draws what Round 4 left
out; see "Drawn in Round 5, not yet confirmed" below.

This page says what was decided, what the code has today, and the order to
build in. Delete it when the work ships.

It changes parts of other designs. It replaces the New door and the order
of the sidebar decided in
[sidebar-new-chat-plan.md](sidebar-new-chat-plan.md). The glass sidebar, the
rail, the tabs and the action toolbar are in [design.md](../build/design.md),
under The shell. The side pane is not the per-pane panel that
[context-panel-plan.md](context-panel-plan.md) removed on 2026-10-29. That
panel listed what a chat touched. The side pane holds whole pages, as the
right pane of a split does today.

## What each persona gets

- **Narrative seeker:** one place to find your way back. The sidebar shows
  what you are reading, and a page a chat cites opens beside the chat, so
  you read both without switching tabs.
- **Quantified self:** the training plan, a chart's rows or a person's page
  stays open beside the chat that talks about it, and comes back when you
  return to that chat.
- **Tech prosumer:** a shell that works like Claude's and looks like
  Linear's: one header row, one sheet of paper, the side pane on ⌘\, the
  sidebar on ⌘B, and rows that re-sort on a spring.
- **Recovery:** Earlier holds what went quiet under the day it was last
  touched. Nothing counts the days since you opened a thing.
- **Data sovereign:** no change.

## Decided 2026-12-11

The shell
- The floating glass sidebar goes. The sidebar sits on the desk with no
  panel of its own, and the paper is the only raised surface. Dark: desk
  `#0A0A0B`, paper `#141415`. Light: desk `#F2F2F0`, paper `#FFFFFF`. The
  paper has a 10px corner and a hairline.
- The tab row and the toolbar row under it go. The main view has one header
  row.
- The main view has no tabs. What is selected in the sidebar is what the
  main view shows. Tabs on top beside a sidebar gave two lists of where you
  are, and the tabs repeated Recents. A page's own tabs stay, such as the
  Inbox's Now, Later and Done.
- The header shows the project and the name all the time: "Half marathon in
  the spring › Shoes for the long runs". A tab used to carry the name, and
  the header takes over that job.
- The picture shows only on the new chat. Chats, pages and the Inbox are
  plain.
- The Glass setting stays a switch, On or Off, as it is in the code today
  (`lib/stores/glass.svelte.ts`). Glass is left on the ∴, the header's
  corner buttons and the home tiles.

The sidebar
- It is open by default, for new users too. It shows more at once than a
  row of tabs.
- Hidden with ⌘B, it leaves nothing behind: there is no rail. The Mac's
  window buttons and the show-sidebar icon move to the start of the main
  header. A strip of door icons beside the sidebar was tried and dropped,
  because it split navigation into two places.
- New is an icon in the sidebar's top row, beside Search, and opens the same
  New menu. The doors are Inbox, Wiki and Skills.
- Rows are mid gray, and only the selected row is bright.
- Recents comes right after the doors, then Projects.

Recents
- Recents sorts for what you are working on. The header names what it sorts
  for: the main item's project ("Recents · Half marathon"), or "Today" when
  the item has none. Now is the Inbox's tab, Active is a word the ontology
  retires, and the ontology already defines pins as the first rows of
  Recents.
- A row that has not been opened or changed for a day folds into Earlier,
  unless it is pinned or related to the main item. Recents always keeps at
  least five rows.
- Earlier is the last row of Recents. It opens in place, grouped by day
  (Yesterday, then weekday names, then dates), ends in "Show all", which
  opens `/recents`, and folds Projects while it is open.
- Rows re-sort on the spring from the tactile guide (about 425 ms). Each row
  glides from its old place, and a new row fades in.

The side pane
- The side pane has tabs, and they belong to the main item. Each main item
  keeps its own set. Pick another item in the sidebar and the pane shows
  that item's set. Go back and the first set returns. Claude's side panel
  works this way.
- A citation or an @-mention clicked in a chat opens in the side pane, and
  the chat stays where it is.
- When the assistant makes or edits a page during a chat, the side pane
  opens by itself to show it.
- The in-app browser belongs to the window. Its one tab stays in the side
  pane whatever the main item is, so picking another chat does not hide it.
- Stepping a day page to the next day starts a fresh set. The next day is
  another item, and Back returns to the first day with its tabs.
- The pane is 480px wide. Its toggle is the last icon in the main header,
  on ⌘\, which no command uses today. The pane's strip ends in + and a
  close.

## The plan's own choices

These were not asked, and neither was anything under The model. They are
written here so the build has a default, and each can change.

- Recents' related sort reads three things: the same project, a link either
  way, and a person both name (see Recents).
- Side sets are kept for the 50 items shown most recently.
- The migration's order, and the pane closed after it.
- A temporary chat asks before you leave it.
- The main header's name can be dragged, as a tab can today.
- Each item remembers whether its pane was open, and the pane's width is
  saved per device.
- A side tab's menu, and + opening the search palette.
- Drag inside Recents still does not reorder it. Pins still move by drag.

## Drawn in Round 5, not yet confirmed

Round 4 left these out. Round 5 of the canvas draws them
(<https://claude.ai/artifact/94s53B3ng2UNfYdyaFGAYM#play-R5-NewChat>), and
each frame makes the choices listed under it. The owner has not confirmed
these choices yet. Build from them unless the owner changes one.

- **The new chat with the picture** (`R5-NewChat`, `R5-NewChat-Light`).
  No Recents row is selected while the main view is a new chat, and the
  New icon in the top row shows as pressed. The main header keeps Back and
  Forward only. It has no name, no split toggle and no bottom line, so the
  picture meets the window edge.
- **The New menu** (`R5-NewMenu`). It opens under the New icon, as wide as
  the sidebar's rows. It lists Chat, Page, Task and Project with their
  shortcuts, the same four `createMenuItems` gives the sidebar today. The
  rest of the sidebar dims while it is open.
- **The side pane's toolbar** (`R5-PaneToolbar`). A 36px row under the
  strip holds Back and Forward for that tab, a status line such as "Edited
  yesterday", and Pin and More at the right. It shows no name, because the
  tab already names the item.
- **The browser in the side pane** (`R5-Browser`, `R5-Browser-Garden`).
  The window's one browser tab sits first in the strip, with a short
  divider before the item's own tabs. While the browser tab is active, the
  item's tabs shrink to icons. Picking another item in the sidebar keeps
  the browser tab first, shrunk to its icon, and shows that item's tabs.
  The browser has its own address row in place of the side toolbar.
- **Dragging the header's name onto a project** (`R5-Drag-Project`). The
  name in the header dims while it is lifted. A small pill with the
  item's icon and name follows the pointer, and the project row under it
  takes the accent tint and an accent outline.
- **Dragging a side tab onto the composer** (`R5-Drag-Composer`). The tab
  dims while it is lifted, the composer takes an accent ring, and its
  placeholder reads "Drop to mention Training plan". Dropping adds the
  item as an @-mention.

## Not drawn

- The server menu and the search palette over the new shell. Both keep
  their current look and only move: the server menu opens from the
  sidebar's top-left name, and search from the top row's search icon.
- The phone. Its drawer shell stays as it is.

## What the code has today

- `lib/stores/window-shell.svelte.ts` keeps one or two panes, each with its
  own tabs and active tab. The desktop saves its tabs in localStorage
  (`virtues-window-tabs`), and the phone saves its one window under
  `virtues-window-mobile`. `migratePerSpaceTabKeys` deletes every key that
  starts with `virtues-window-tabs-`. The address is the left pane's tab,
  with `?right=` naming the right pane's tab. `handleDeepLink` opens or
  folds the split to match the address on Back and Forward, and an address
  without `?right=` folds it.
- 124 files call the store. The calls that open something are
  `openTabFromRoute` (117 calls), `navigate` (30), `openRouteBeside` (26),
  `openInNewTab` (9), `openRouteInSplitOrActive` (8) and `openAside` (5).
  `openTabFromRoute` takes `forceNew`, `paneId`, `preferEmptyPane` and
  `focusExisting`, and about 60 calls pass `focusExisting`, every sidebar
  row among them.
- Every call acts on the focused pane. A day page stepping to the next day,
  or a link inside the right pane, stays in the right pane. "Beside" means
  the pane opposite the focused one.
- `openRouteInSplitOrActive` serves the assistant's opens and your clicks on
  Open in a result card. When the window is not split, it opens a new tab in
  the same pane and never splits.
- `keepAlive.ts` keeps the views of recently shown tabs mounted, so
  switching between two tabs is instant, and `scrollMemory.ts` keeps each
  tab's place. A temporary chat's view is the only copy of that chat
  (`mustStayMounted`): unmounting it deletes the conversation.
- A new chat stays at `/` or `/chat` until its first turn is saved, and then
  `promoteNewChatRoute` moves the tab to `/chat/<id>` (`ChatView.svelte`).
  That first turn is also when the assistant may make a page.
- `WindowHeader` draws the sidebar's top row and one `WindowTabBar` per
  pane. `TabContent` draws an `ActionToolbar` above every view, with back and
  forward for that tab. On the desktop, `usePageActions` sends a view's
  controls only to the toolbar. `SplitContainer` draws the panes, and
  `tabs/split.ts` moves a tab into a new pane on a spring.
- Code outside the store reads or sets the pane fields directly: the
  sidebar works out its selected row from the focused pane
  (`HomePanel.svelte`), `skills/sites.svelte.ts` sets `activePaneId`, and
  `ActionToolbar`, `SwipeNav`, `ChatView`, `PageDetailView`,
  `refs/identity.svelte.ts`, `dndManager` and the app layout read them.
- A tab can be dragged onto a project row to file it, or onto a composer to
  mention it (`dndManager.svelte.ts`).
- `UnifiedSidebar` is the glass panel when open and a rail of icons when
  closed. A new user starts with it closed (`routes/(app)/+layout.svelte`).
  `HomePanel` lists the doors, Projects, then Recents: pins first, then
  chats in no project and pages, ordered by the later of their last change
  and your last visit (`sidebar/recents.svelte.ts`), as many as fit up to
  ten. A filter narrows Recents to one kind. While the pointer or the
  keyboard is in the sidebar, Recents keeps its order and catches up when
  you leave. Sidebar rows already carry the working ∴ and the unread dot
  that tabs carry.
- Recents lists only chats, pages, projects and sites. A tab can also be a
  day, a person, the wiki, Settings, a source, the browser, a temporary
  chat and more.
- Keys: ⌘⇧[ and ⌘⇧] step through the focused pane's tabs, ⌘⇧T reopens a
  closed tab, ⌘B shows or hides the sidebar, and ⌘1 to ⌘7 open the seven
  projects in the sidebar. ⌘W opens the Wiki. Nothing uses ⌘\.
- On the Mac the in-app browser is one tab. A new page in it reuses the
  Browser tab in either pane, and `openAside` makes one only when there is
  none (`components/tabs/browserPaneListener.ts`). Web links and the API key
  dialog open it too.
- In the Mac app the traffic lights sit on `CENTRE_Y` (27) in
  `src-tauri/src/traffic_lights.rs`, and their x comes from the rail's
  width.
- The phone has one window (`singleWindow`), no split and its own drawer.
  Every "beside" already opens in place there.
- Page backlinks have an endpoint (`/pages/<id>/backlinks`). What a chat
  cited and mentioned is read from its transcript
  (`chat/about/inThisChat.ts`). No call returns the things related to one
  item.
- A tab counts as a visit only while it has focus for a few seconds
  (`visits.svelte.ts`).

## The model

The panes become one main item plus a side set for each main item:

```ts
interface ShellState {
	main: Tab; // its history is the window's Back and Forward
	sides: Record<string, SideSet>; // keyed by the main item's route, or a new chat's tab id
	focus: 'main' | 'side';
	browser: Tab | null; // the one Browser tab, shown in the side pane under any item
	sideWidth: number; // px, saved per device
}

interface SideSet {
	tabs: Tab[];
	activeTabId: string | null;
	open: boolean; // closing the pane keeps its tabs
}
```

- **Calls act on the surface they come from**, as they act on the focused
  pane today. A call from the main view or the sidebar acts on the main
  item. A call from a view in the side pane acts on that tab. The day page
  in the side pane steps to the next day there, and the chat beside it
  stays.
- **A set's key is the main item's route, and it moves with the item.** A
  new chat has no route of its own yet, so its set is keyed by its tab's id
  until `promoteNewChatRoute` gives it one. When that happens, or `updateTab`
  or `retarget` moves the main item to a new route, the set moves to the new
  key. Two new chats never share a set. `navigate` to another route opens
  another item, with its own set.
- **Back and Forward move the main item.** Each entry brings back that
  item's set as it is now. An address without `?right=` closes the pane only
  when the address is typed or opened from a link, never on Back or Forward.
- **Switching items stays instant.** `keepAlive` keeps the last few main
  items mounted, and `scrollMemory` keeps their place. A temporary chat stays
  mounted while it is on the Back stack, and leaving one asks first.
- **Duplicate checks look only at what is on screen**: the main item and the
  current side set. A thing open under another item opens again here.
- **Saved state moves to a new key** that does not start with
  `virtues-window-tabs-`. On the first load the desktop's old tabs migrate:
  the left pane's active tab becomes the main item, and the right pane's
  tabs, then the left pane's other tabs, become its side set, with the pane
  closed. Nothing is dropped, so a temporary chat survives. The phone's key
  is left alone.
- Sets are kept for the 50 items shown most recently, so saved state stops
  growing. Deleting an item drops its set, and the main view goes back one
  step, or to a new chat.

The store keeps its method names while their meaning changes, so the 124
files that call it do not all change in one commit. Slice 6 renames them.

| Today | After |
|---|---|
| `openTabFromRoute`, `navigate`, `openOrFocusChat`, `newChat` | Replace the item on the calling surface and push it onto that surface's Back. With `focusExisting`, bring the thing to the front if it is on screen. |
| `openTabFromRoute` with `forceNew`, and `openInNewTab` (⌘-click, "Open in new tab") | Open beside. Menus say "Open beside", and `openMenuItems.ts` drops the item that would now repeat it. |
| `openRouteBeside`, `openAside` | Add a tab to the current side set and open the pane. From the side pane, the tab joins the same strip. |
| `openRouteInSplitOrActive` | Add a tab to the set of the chat the call came from, which may not be the main item when a chat replies in the background. It takes that chat's route as a new argument. The pane opens by itself to show it. |
| `moveTabAcross`, `moveTabToPane`, a tab dragged to an edge | "Open here" on a side tab, which makes it the main item. |
| `cycleTab` (⌘⇧[ and ⌘⇧]) | Step through the side pane's tabs. |
| `reopenClosedTab` (⌘⇧T) | Reopen the last side tab closed under this main item. |
| `enableSplit`, `disableSplit`, `setPaneWidth` | Open, close and size the side pane. |

`openEntityTab` has no callers and goes in slice 6. `MiniLive.svelte`
remembers the tab id where voice started. It keeps the main item's id
instead.

## Recents

- Your pins come first, as today, then chats in no project and pages.
- The header names what Recents sorts for (see Decided). The kind filter
  stays, and the header then names the kind.
- **The sort uses no model in its first version.** Rows related to the main
  item come first: in the same project, linked to or from it (page
  backlinks, what a chat cited or mentioned), or naming the same person.
  The rest follow by the later of last change and last visit, as today. A
  new server read returns the related routes for one item, so the sidebar
  does not read a transcript per row.
- **Rows move only when the main item changes.** The order Recents already
  keeps while the pointer is in the sidebar stays.
- **Earlier.** A row that has not been opened or changed for a day moves to
  Earlier, unless it is pinned or related to the main item. Recents always
  shows at least five rows, so a quiet morning still has some. A page kept
  open beside a chat counts as opened while it is on screen, so it does not
  drift into Earlier.
- The selected row is the main item, whichever surface has focus.
- Recents and Earlier show no counts.

## The side pane

- It is resized by dragging its edge, and the width is saved per device.
- Closing it keeps its set, and the toggle or ⌘\ opens it again.
- The strip holds the item's tabs, then +, then a close. Tabs follow
  today's rules: one width, shrinking together, with the working ∴ and the
  unread dot. + opens the search palette, and what you pick opens as a tab
  in the pane.
- Under the strip, each side page keeps an `ActionToolbar`: back and
  forward for that tab, its name, its status and the controls its view
  hands over. The canvas draws none, but a side tab has its own history and
  views hand their controls only to a toolbar.
- A side tab's menu has Open here, Copy link, Pin and Close.
- The in-app browser is the window's one Browser tab, not part of any
  item's set. It stands at the start of the strip under every item until you
  close it. `browserPaneListener.ts` keeps reusing it.
- The phone has no side pane. Beside opens in place, as it does today.

## The main header

One row across the main view replaces the tab strip and the action toolbar.
It holds back and forward, the project and the page's name, the page's
status and actions, then the side pane toggle. `ActionToolbar` moves up into
this row and is not rewritten, but its name shows all the time instead of
once the heading scrolls away. The name can be dragged, as a tab can today, to file the item in a project or
mention it in a composer.

design.md lists "a one-row header" under Removed designs: on 2026-11-15 the
page's tools moved to the window's corner while the tabs kept the row, and
they went back under each tab the same day. This row is different because
there are no tabs: the row belongs to the one page under it, so the tools
stay above the page they act on.

With the sidebar hidden, the row starts with the Mac's window buttons and
the show-sidebar icon. The traffic lights' y (`CENTRE_Y`) follows the row's
height, and their x is set from the rail's width today, so both change in
`src-tauri/src/traffic_lights.rs` when the rail goes.

## Slices

Each slice leaves the app working.

1. **Flat sidebar.** New values for `--desk` and `--page` in `themes.css`
   for both themes, the sidebar off glass, gray rows with only the selected
   row bright. The picture (`window-scene` in `routes/(app)/+layout.svelte`)
   shows only while the main view is a new chat.
2. **The model.** `window-shell.svelte.ts` moves to the main item and side
   sets behind today's method names, with the migration and the address.
   `SplitContainer` draws the main view and the side pane, and
   `WindowTabBar` draws only the side strip. The tab row over the main view
   goes. The direct readers of the pane fields listed above move to the new
   fields. Most of `window-shell.svelte.test.ts` checks today's pane shapes
   and is rewritten. New tests cover the migration, calls from the side
   pane, a new chat's set moving when it gets its id, Back across items, and
   a temporary chat surviving a switch.
3. **The main header.** `ActionToolbar` moves up into the window's top row
   with the pane toggle, and `WindowHeader` keeps only the sidebar's top
   row. ⌘\ and the side tab's menu. The hidden sidebar with no rail, and
   the new-user collapse in `routes/(app)/+layout.svelte` removed.
4. **Recents and Earlier.** The project in the header, Earlier opening in
   place and grouped by day, Show all, Recents above Projects, and New as an
   icon in the top row (`HeaderMark`, `sidebarDoors.svelte.ts`).
5. **The related sort.** The server read for related routes, the sort, and
   the re-sort motion.
6. **Rename and sweep.** Rename the store's methods to their new meaning
   across the callers, including the mocks in `access.test.ts` and
   `ServerTaskOpen.svelte.test.ts`, and delete the ones no caller uses
   (`openEntityTab`, `closeTabsToLeft` and the like).
7. **Docs.** `design.md`: The shell (Window header, Sidebar, Tabs, Action
   toolbar), Materials (Desk and Glass, whose Glass setting still lists
   four levels though the code has been a switch for a while), and Removed
   designs (the floating glass sidebar, the tab row, the rail, New as a
   door). "Where a picture goes" in `agents/build/backgrounds.md` and the
   manual's `docs/use/backgrounds.md`. In the manual, the glossary's Site entry, which says a site
   "opens as a tab" (`docs/understand/glossary.md`). The ontology, if "side pane" or
   "Earlier" becomes a word the app uses. Then delete this plan.
