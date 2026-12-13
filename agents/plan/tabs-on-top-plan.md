# Tabs on top

**Status:** built and committed on `wave` 2026-12-12. All seven code
slices are in, and design.md describes the strip. Still open: the owner
checks the side pane (slice 2) and the boards T-Chat to T-Narrow (slice 3)
in the Mac app, and the manual page, which waits for a release. The design is drawn on the
Claude Design canvas "Tabs on top"
(https://claude.ai/artifact/3TC9cxEniiRfvTQDNwzzWr, 17 boards). The owner's
decisions are under "Decided", and none is open. Delete this plan when tabs
on top ships. What
remains is the text in [design.md](../build/design.md#sidebar) and a page
in the manual.

The Mac app is a browser now, and people who spend the day in a browser
work in tabs. This plan adds a third way for the hidden sidebar to look: a
strip of real tabs across the window's top row. The sidebar stays open by
default. Setup asks once which layout a person wants, and the answer can be
changed later from the sidebar's right-click menu and from Settings ·
Appearance.

## What the owner asked for

- 2026-12-12: "a 'choose your format -- sidebar vs tabs?' esp since now
  were a browser?", then "Mock it now".
- On the canvas, about a board with the sidebar's icons and the tabs
  together: "Yes, cut it".
- Asked to choose between tabs that follow Recents and tabs that stay until
  closed: "Real tabs".
- For the four questions the canvas left open: "use your suggestions for
  the open questions".
- "write a plan for building tabs on top, the onboarding 'sidebar or top
  tabs' choice, and where in settings this changes".
- Asked whether to take the plan's eight proposed answers or settle them
  one at a time: "Go through them". The owner took seven of the proposed
  answers and chose "Every desktop" for where Setup asks.

## Decided

1. **Tabs show only while the sidebar is hidden.** Tabs on top is a third
   style for the hidden sidebar, beside Show icons when hidden and Hide
   completely. The main view never has tabs while the sidebar shows: the
   2026-12-11 decision against a tab row beside the sidebar stands
   ([design.md](../build/design.md), "The tab row over the main view").
2. **The choice is one of three.** The right-click menu reads Show icons
   when hidden, Show tabs when hidden, Hide completely. The icons and the
   tabs together were cut.
3. **Real tabs.** A tab stays until you close it, in the order you put it
   in. The strip has no project filter, no cap and no Earlier. Recents was
   turned down as the source because it re-sorts for the main item and
   folds quiet rows away, so its tabs would move or vanish on every click.
4. **The four answers drawn on the canvas's fourth row:**
   - Hiding the sidebar again brings back your last tabs. The item you had
     open joins them at the end, selected, unless it is already a tab.
   - A link opens in the same tab. ⌘-click, or Open in a new tab in the
     link's menu, opens a new tab.
   - You drag a tab to move it, and the others open a gap.
   - A narrow window shrinks the tabs to 112px, then the strip scrolls,
     keeping the selected tab in view.
5. **Setup asks "Sidebar or tabs on top"** (owner, 2026-12-12).

The eight below were settled on 2026-12-12, one question at a time. The
quoted words are the answers the owner picked.

6. **The browser's keys in tabs mode** ("Browser keys"). ⌘W closes the
   tab, ⌘1 to ⌘8 pick tabs, ⌘9 picks the last and ⇧⌘[ ] step through main
   tabs. With the sidebar shown the keys keep today's meanings, so three
   keys change meaning with the mode.
7. **Open beside is ⌥⌘-click in tabs mode** ("⌥⌘-click"), and the menu row
   in both modes. With the sidebar shown, ⌘-click still opens beside.
   Nothing in the app used ⌥⌘-click on a link.
8. **The choice is saved on this device** ("This device"), as the hidden
   style and the sidebar's width are. Nothing goes on the profile, so a
   laptop and a large display can differ.
9. **Setup asks on every desktop** ("Every desktop"): in the desktop apps
   and in a desktop browser, never on a phone layout.
10. **A search result opens in a new tab after this one**, or selects the
    tab that already has it ("New tab or open one").
11. **Links inside a door open in the door's tab** ("In the door's tab").
    Picking the selected door again returns it to its front page.
12. **The words are the drafts** ("Keep the drafts"): Layout; Sidebar and
    Tabs on top; Show tabs when hidden; When the sidebar is hidden, with
    Show icons, Show tabs and Hide completely; Find a tab; Recently closed;
    "Ask anything, or type a web address"; and the two help lines.
13. **One new tab page** ("Yes, one page"). ⌘T opens the page that takes a
    question or an address with the sidebar shown too, so asking comes to
    the new web page for everyone in the Mac app.
14. **Go to and Create on the strip** (owner, testing the strip on
    2026-12-12: "should also have some sort of 'goto' icon and '+create
    new' icon right?"). Go to stands after Search, and + opens the
    sidebar's Create menu, so + means Create in both modes. Both menus open
    under their icon when the pointer rests there, like the sidebar's rows
    (owner: "open on hover like they do w sidebar"). ⌘T still opens a new
    tab at once.

## What the code has today

Paths are under `apps/web/src/`.

- **The hidden style** is `sidebarState.hiddenStyle`
  (`lib/stores/sidebarState.svelte.ts`), `HiddenStyle = "icons" | "none"`,
  default `icons`. It is saved on this device only, as
  `virtues-sidebar-hidden-style`. Shown or hidden is
  `virtues-sidebar-collapsed`, toggled by ⌘B (`UnifiedSidebar.svelte`).
  `railShown` and `hiddenWidth` derive from the two. The menu is
  `lib/sidebar/hiddenMenu.ts`.
- **The top strip** is the `.strip` class on `SplitContainer.svelte`: the
  header row runs across the window on the desk and the cards start under
  it. It is on while the rail shows. No separate strip component exists.
  With the sidebar hidden, the main header (`components/tabs/ActionToolbar.svelte`)
  adds a lead block (Show the sidebar, Search, New) and leaves room for the
  traffic lights (`lightsRoom`, from `lib/tauri/trafficLights.svelte.ts`).
  The lights sit on `CENTRE_Y = 37` (`src-tauri/src/traffic_lights.rs`).
- **The window's model** is `lib/stores/window-shell.svelte.ts`, saved as
  `virtues-window-shell` (version 11). The main view shows one item, and
  `stack` with `index` is its Back and Forward, capped at 50. `sides` holds
  the side pane's tabs for each main item, by route. A main change is a
  `pushState`; the URL is the main route plus `?right=` for the side tab.
  `Tab.pinned` means a compacted side tab. The ⇧⌘T memory covers side tabs
  only and is lost on reload.
- **The side pane's strip** is `components/tabs/WindowTabBar.svelte`
  (1,200 lines). It already has equal-width tabs, shrinking then scrolling,
  the open and close motion, the working ∴ and unread dot, the hover card
  (`TabHoverCard`), drag through `svelte-dnd-action`, and the new-tab menu
  on + (`newTabMenuItems`).
- **Hidden views** follow `lib/tabs/keepAlive.ts`: the visible tabs stay
  mounted, plus the four looked at most recently (`KEEP_HIDDEN`).
- **The main header already names the project** before the item, "Half
  marathon › Shoes for the long runs" (`lib/tabs/itemProject.ts`).
- **Pins** are on the server (`/api/pins`, `lib/stores/pins.svelte.ts`),
  with `add`, `remove`, `reorder` and `isPinned`. **Doors** are Inbox, Wiki
  and Skills, in the order and with the hidden ones saved on the profile as
  `sidebar_doors` (`lib/stores/sidebarDoors.svelte.ts`).
- **Web pages** are main items at `/web/<id>` (`lib/stores/webPages.svelte.ts`,
  saved as `virtues-web-pages`). A page off screen for 30 minutes is
  suspended (browser plan slice 5). A web link in a chat opens beside
  (`lib/utils/webLinks.ts`, `openSite(url, 'side')`), and ⌘-, Ctrl- or
  Shift-click opens it in the default browser.
- **The phone** mounts `MobileShell` instead of the desktop shell when
  `mobileLayout.isMobile` (`routes/(app)/+layout.svelte`). Tabs on top is
  desktop only.
- **Setup's You step** (`lib/components/setup/steps/StepNames.svelte`)
  already has Appearance and Background rows beside a small picture of the
  app (`YouPreview.svelte`) that redraws as you pick. In the Mac app, Setup
  and the app share one origin (`virtues://localhost`, `own_copy` in
  `src-tauri/src/main.rs`), so a choice saved on the device in Setup is
  there when the app opens.
- **Settings · Appearance** (`components/settings/AppearanceLab.svelte`) has
  the groups Looks, Color, Type, Background, Sound and Accessibility. No
  sidebar or layout setting exists. `lib/settings/index.ts` lists settings
  for search and ⌘K; it stores nothing.
- **Keys today** (`lib/shortcuts/registry.svelte.ts`; the Mac app has no
  menu bar):

  | Key | Today |
  |---|---|
  | ⌘T | New web page (Mac app) |
  | ⌘W | Open the Wiki |
  | ⇧⌘T | Reopen a closed side tab |
  | ⌘N | New chat |
  | ⌘1 to ⌘7 | Open project 1 to 7 |
  | ⇧⌘[ and ⇧⌘] | Previous and next side tab |
  | ⌘[ ⌘] ⌘L | Back, forward and the address, on a web page only |
  | ⌘8, ⌘9, Ctrl-Tab, ⇧⌘A | Nothing |

## The shape

### One model

`HiddenStyle` gains `tabs`, and `sidebarState` gains
`tabsShown = collapsed && hiddenStyle === "tabs"`. "Tabs mode" below means
`tabsShown`. ⌘B and the show and hide buttons work as today: with the tabs
style, hiding the sidebar shows the strip and showing it hides the strip.
The motion is the Main board's: the sidebar slides out on
`--motion-sidebar` while the strip fades down into the top row and the main
card moves up and left to its new place.

With the sidebar shown, the main view works exactly as it does today, on
the window's one `stack`. The tab set waits, unchanged. This is what keeps
the change away from people who never pick tabs.

### The strip

The strip is the top strip's row (`.strip`), so the traffic lights never
move and no card is cut around them. From left to right:

- The lights, then Show the sidebar (⌘B), Search (⌘K) and Go to, the
  sidebar's Go to menu under its icon (decision 14). The main header's
  lead block leaves it in tabs mode, and the header needs no room for the
  lights.
- **The doors** as icon-only pinned tabs: Inbox, Wiki and Skills, in the
  profile's order and without the hidden ones. The Inbox carries the unread
  dot (`inboxDot`), never a count.
- **Your pins** as pinned tabs with their titles, 124px each, in the pins'
  order. A pinned tab has no ×.
- A thin divider, then **the tabs**, each the same width whatever its
  title, shrinking together to 112px and then scrolling, with the scrolled
  edge fading. The selected tab stays in view.
- **+** opens the sidebar's Create menu: Chat, Page, Task, Project and
  Web page, each opening in a new tab (decision 14). ⌘T opens a new tab
  at once.
- **⌄** at the right end opens the list of every tab (⇧⌘A).

The main card starts under the strip, at the window's inset on the left.
Its own header row stays: Back and Forward for the selected tab, the
project › name, and the page's tools. Full screen hides the lights, and the
strip starts at the inset.

**A shared tab row.** The tab element, the shrink-then-scroll, the open and
close motion, the marks, the hover card and dragging move out of
`WindowTabBar` into one component used by both strips. The side strip keeps
its rule of shrinking down to icons; the top strip passes a 112px floor.
This is the largest piece of work and the one that keeps a second tab
implementation from starting.

### A tab

- A tab is any main item: a chat, a page, a wiki page, a project, a web
  page, a Settings page. Its title, glyph and marks come from where the side
  tabs get them (`identityOf`, `tabGlyph`, `chatActivity`).
- **Each tab has its own Back and Forward.** A tab holds its own stack and
  index, capped at 50 as the window's is. Selecting a tab swaps its stack in
  as the window's `stack` and `index`, so `pushMain`, Back and Forward work
  unchanged. Switching tabs uses `replaceState`, so a browser's own Back
  button never switches tabs.
- **One tab for each item.** Opening something that is already a tab
  selects that tab, as opening something beside that already shows brings
  it to the front today. Web pages are separate pages each time, so two
  tabs of one site are allowed.
- **Only the visible tab stays mounted**, plus the four most recent, by the
  rule in `keepAlive.ts`.
- **A tab's menu**: Pin, Copy link, Open beside, Close, Close other tabs.
  Pin adds a pin (`pinsStore.add`) and the tab moves into the pinned group.
  Unpin puts it back as the first plain tab. The main tab's pin state is
  read from `pinsStore.isPinned`, never from `Tab.pinned`, which already
  means a compacted side tab.

### Doors and pins

A door tab and a pinned tab navigate like any tab: a link inside the Wiki
opens in the Wiki tab, and Back returns to the Wiki's front page. Picking a
door tab that is already selected returns it to its front page. The door is
the selected look whenever its tab is selected, as the Inbox stays selected
on any of its views today. A door cannot be closed; it can be hidden with
Customize sidebar, as now.

### Opening things

| What | Sidebar shown (unchanged) | Tabs mode |
|---|---|---|
| A link to a page, a record or a person | This view | This tab |
| ⌘-click on such a link | Open beside | A new tab, after this one |
| ⌥⌘-click on such a link | Open beside | Open beside |
| A web link in a chat | Beside | Beside |
| ⌘-click on a web link | Default browser | A new tab |
| Shift-click on a web link | Default browser | Default browser |
| Open beside, from a menu | Beside | Beside |
| New chat, page, task or project | This view | A new tab |
| A search result (⌘K) | This view | A new tab, or the open one |

A web link in a chat keeps opening beside in both modes, so you read the
page with the chat still in view. Open beside keeps its menu row in tabs
mode, and its key there is ⌥⌘-click (decision 7).

⌘-click is read separately today in seven places: `Ref.svelte`,
`Markdown.svelte`, `PagesView.svelte`, `HomePanel.svelte`,
`TaskList.svelte`, `HomeQuickNav.svelte` and the editor's links
(`lib/document/links.ts`). Slice 4 moves them onto one helper that knows
the mode, so the table above is decided in one place.

### Closing, reopening and the list

- **Closing a tab removes it from the strip and changes nothing else.** A
  chat or page is not deleted, and Recents still lists it when the sidebar
  shows. Closing the selected tab selects the one to its right, else to
  its left. Closing the last plain tab leaves the doors and pins, and the
  main view opens a new tab.
- **Recently closed** keeps the last ten closed tabs, main and side, each
  with where it was, its own Back list and the time. It is saved with the
  window, so it survives a restart. ⇧⌘T reopens the newest where it was.
  The side pane's closed memory moves onto the same list, so there is one.
- **The ⌄ list** shows every open tab, pins first, with a "Find a tab"
  field that filters by title, and Recently closed under it with times.
  Picking a row selects or reopens it.

### Switching between the sidebar and tabs

Hiding the sidebar with the tabs style: if the main item is already a tab,
that tab is selected. If not, the main item joins at the end as a new tab
carrying the window's Back list, selected (board T-Return). Showing the
sidebar again leaves the tabs as they are. Peeking at the sidebar and
hiding it changes nothing.

The first time the tabs style is used, the tab set is empty, so the strip
shows the doors, the pins and the main item as the one tab.

### The side pane

The side pane is unchanged. Its tabs belong to the main item, keyed by
route, so switching main tabs brings each item's side tabs with it (board
T-Side). A side tab dropped on the strip becomes a main tab where it is
dropped, as dropping it on the main view makes it the main item today
(`moveToMain`).

### Web pages

- **The new tab page** is the new web page's start, with its box taking a
  question as well as an address: "Ask anything, or type a web address".
  An address opens the page in this tab; anything else starts a chat in
  this tab. The history list stays under the box. ⌘T opens the same page
  with the sidebar shown, so there is one new tab page. Outside the Mac
  app, which has no web pages, + opens a new chat.
- **A web tab** is suspended after 30 minutes off screen, the browser plan's
  existing rule, which does not depend on Earlier.
- **Closing a web tab** suspends its page at once. ⇧⌘T restores it with
  its back list, from the same `interactionState` the suspension keeps.

### Keys in tabs mode

| Key | Tabs mode | With the sidebar shown |
|---|---|---|
| ⌘T | New tab | New web page, which is the new tab page |
| ⌘W | Close the tab; nothing on a door or a pin | Open the Wiki |
| ⇧⌘T | Reopen the last closed tab | Reopen the last closed tab |
| ⌘1 to ⌘8 | Tab 1 to 8, doors and pins counted | Project 1 to 7 |
| ⌘9 | The last tab | Nothing |
| Ctrl-Tab, Ctrl-⇧-Tab | Next and previous tab | Nothing |
| ⇧⌘[ and ⇧⌘] | Previous and next main tab, or side tab while focus is in the side pane | Side tabs |
| ⇧⌘A | The list of every tab | Nothing |
| ⌘N | New chat in a new tab | New chat |

Three keys change meaning with the mode: ⌘W, ⌘1 to ⌘8 and ⇧⌘[ ]. The
person who picks tabs picks the browser's habits, and the sidebar-mode
meanings point at things the strip does not show (the projects' order, the
Wiki door). The owner chose this (decision 6).

**In a desktop browser** the strip sits inside the browser's own tab, and
the browser keeps some keys for its own tabs and windows. Measured in Chrome
and Safari on a Mac on 2026-12-13: both keep ⌘T, ⇧⌘T, ⌘W, ⌘N, ⇧⌘N, ⇧⌘[,
⇧⌘], Ctrl-Tab and Ctrl-⇧-Tab, and Safari also keeps ⌘, (its Settings), ⇧⌘H
(its Home page) and ⌘9. ⌘B, ⌘K, ⇧⌘A, ⇧⌘E and ⌘1 reach the page in both.
Firefox was not measured and is treated like Chrome. A tooltip or menu row
leaves off a key the browser keeps (`shortcuts.hint`, with the list in
`lib/shortcuts/registry.svelte.ts`), so there a tab is opened, closed and
switched by clicking.

### What is stored

All of it on this device, with nothing new on the server:

- `virtues-sidebar-hidden-style` takes the value `tabs`.
- `virtues-window-shell` goes to version 12 and gains `tabs` (each an id,
  a stack and an index), the selected tab's id, and `closed` (ten entries,
  main and side). Version 11 loads as an empty tab set.
- Pins and doors are read from where they are today.

[privacy-boundary.md](../build/privacy-boundary.md) needs no change.

## Setup's question

On the You step, a third row under Appearance and Background:

- **Label** "Layout", a `Segmented` with **Sidebar** and **Tabs on top**,
  Sidebar picked. Continue never waits on it.
- **The picture beside it** (`YouPreview`) draws the choice: a sidebar
  column, or the strip with three tab shapes, in the appearance and on the
  background already picked.
- **The line under it**: "You can switch later. ⌘B shows and hides the
  sidebar." (draft)
- Picking writes this device's state at once: Sidebar leaves the sidebar
  open and the hidden style as it is; Tabs on top sets the style to `tabs`
  and hides the sidebar, so the app opens with the strip after Meet
  yourself.
- The row shows on every desktop layout, in the apps and in a desktop
  browser (decision 9), and never on a phone layout.

Setup runs once for a server, so a second desktop starts with the sidebar.
The answer is not sent anywhere and not kept on the profile (decision 8).

## Settings

Settings · Appearance gains a group, **Layout**, after Background:

- **"When the sidebar is hidden"**, a `Segmented` with Show icons, Show
  tabs and Hide completely, applied at once, the same choice as the
  right-click menu.
- A line under it: "⌘B shows and hides the sidebar."
- A row in `lib/settings/index.ts` so search and ⌘K find it under
  "tabs", "tabs on top", "sidebar", "layout" and "icons".

The setting is on this device, as glass, text size and the sidebar's width
already are on this page.

## Slices

1. **The model.** `tabs` in `HiddenStyle`, `tabsShown`, per-tab stacks in
   `window-shell`, one tab per item, Recently closed for main and side tabs,
   version 12 with the load from 11, and tests in
   `window-shell.svelte.test.ts`. Nothing on screen changes.
2. **The shared tab row.** Out of `WindowTabBar`, which then uses it. The
   side pane must look and move exactly as it does now. The owner checks
   the side pane in the Mac app.
3. **The strip.** The strip in the top strip's row, doors and pins as
   pinned tabs, +, the ⌄ list, the lead block moving up, the switch in and
   out with its motion, narrow windows and full screen, and Show tabs when
   hidden in the right-click menu. The owner checks the boards T-Chat to
   T-Narrow against the app.
4. **Opening and keys.** The opening table, the one helper for modifier
   clicks, the keys table, which keys reach the page in a desktop browser,
   the side pane focus rule and dragging a side tab onto the strip.
5. **Web tabs.** The new tab page that takes a question, closing a web tab
   suspends it, and ⇧⌘T restores it. Mac app only.
6. **Settings.** The Layout group and the search row.
7. **Setup.** The row on the You step and its picture, on every desktop
   layout.
8. **The docs.** design.md describes the third style and its strip, a
   manual page under `docs/use/` once a release carries it, and this plan
   is deleted.

Slices 6 and 7 can be built any time after slice 1, but should not ship
before slice 3.

## What each persona gets

- **Narrative seeker:** nothing changes by default. Setup adds one row,
  with Sidebar already picked, and Continue does not wait on it. Someone
  who reads a few pages across a week can keep them open as tabs, where
  they stay put.
- **Quantified self:** nothing changes by default. A chat with a chart and
  the pages it draws on can stay open side by side as tabs.
- **Tech prosumer:** the main audience. The browser's habits (⌘T, ⌘W, ⌘1
  to ⌘9, ⇧⌘T, pinned tabs, dragging), in a polished strip, picked in Setup.
- **Recovery:** the strip shows no count, Recently closed is a plain list,
  and nothing asks anyone to tidy their tabs.
- **Data sovereign:** the open tabs and the choice stay on the device, and
  nothing new leaves the server.
