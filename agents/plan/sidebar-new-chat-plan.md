# Sidebar, New menu and new chat

**Status:** designed on 2026-12-02. Steps 1 to 6 and the top row are built
and step 7 is not. On 2026-12-11 the shell changed three things this page
describes ([design.md](../build/design.md), under The shell): New is an icon
in the top row, Recents comes before Projects, and the closed rail is gone. The design is one board, the master copy, on a Claude Design canvas:
<https://claude.ai/artifact/74YrNN5wPDWwKhhRURgH5L#artboard-NewChat>. The
canvas is private to the owner. Press Play on the board and it works: the
sidebar folds, the New menu opens, the composer takes a message and dictation.
Two more boards on the same canvas are reference: the drag states, and the New
menu alone.

Build from the master board. This page says what on it was decided by the
owner, what is the designer's choice and not yet confirmed, what the code has
today, and the order to build in. Delete this page when the work ships.

It follows the projects work in [threads-plan.md](threads-plan.md): projects
replaced threads, so the sidebar that listed doors and threads is redrawn
around projects.

## What each person gets

- **Narrative seeker:** fewer rows to read past, the Wiki one click away, and
  Yesterday named on the first screen.
- **Quantified self:** a tracked project is one click from anywhere, and Tasks
  and Calendar are named on the first screen.
- **Tech prosumer:** a New menu with a key command on every row, a sidebar
  that folds, and motion that follows the app's own timing.
- **Recovery:** no counts anywhere. A dot means something is waiting and
  carries no number. Nothing marks a date as passed.
- **Data sovereign:** no change.

## Decided by the owner, 2026-12-02

Sidebar
- The doors are New, Inbox and Wiki. Tasks, Pages and Bookmarks leave
  the sidebar ("rm tasks", "rm pages too", "rm bookmarks (its navvable from
  wiki)").
- "New" replaces "Create".
- Search is an icon in the sidebar's top row, left of the icon that hides
  the sidebar, "so it doesnt take up room in the sidebar vertical list". It
  opens the search palette the app has today. This replaced the Search row
  decided earlier the same day.
- The top row is the ∴ and your assistant's name, with no chevron, and
  opens a menu: your server's name and version first, then Settings,
  Sources, Devices and Help (canvas option "A with B inside it"; the row's
  name changed to the assistant's on 2026-12-03). The menu is as wide as
  the sidebar's rows and the list steps back behind it, like the New menu
  (owner, 2026-12-03). Settings has no row in the sidebar, open or
  closed: the owner removed the rail's Settings glyph on 2026-12-03 ("it
  just lives in the menu dropdown"). The closed rail's top is the sidebar
  glyph, which only shows the sidebar.
- Projects and Recents are section rows with the same height, corner and
  hover fill as an item row. The label is "Recents".
- There is no Pinned section ("no more pinned in sidebar, pinned things go
  to the top of 'recents' with a pin icon mark filled in on the right").
  This replaced the Pinned section row decided earlier the same day.
- The sidebar lists the first seven active projects, in your order, and
  nothing in it scrolls on its own. There is no "All projects" row ("no all
  projects row, user can hit projects to get there"). ⌘1 to ⌘7 open them.
- A project in the sidebar is its glyph in the project's color, with no
  tile behind it ("drop the tile, keep the colored project icon").
- Projects is a section row like Recents, and its projects are not
  indented. A door that also folds was drawn and rejected.
- The Recents row opens all recents, and its chevron folds the list.
- Inbox shows a dot when something is waiting. It means your server raised
  something since you last opened the Inbox, and opening the Inbox clears it
  (owner, 2026-12-03, chosen from options: "When you open the Inbox").
- A project shows a dot when your server filed something into it since you
  last opened its page. Only a tracked project can show one, and opening its
  page clears it (owner, 2026-12-03, chosen from options: "Tracked only,
  clears on open").
- People cannot add sections. A drop at the bottom of the list that made a
  section, and then one that made a project, were both drawn and removed.
- Drag and drop works across the lists: a row to the pins and back, a row
  onto a project, and a row onto the Projects row to start a project with it.

New menu
- Four rows: Chat, Page, Task, Project. Each shows its key command. There is
  no temporary chat row, no text field and no description under a row.
- While the menu is open, the rest of the sidebar fades and blurs lightly.

New chat
- The app's own layout: one 38rem column, left aligned.
- A smaller headline, with no period.
- A one-line composer, fully rounded. The plus sits on the right, beside the
  last button.
- The plus opens one menu: Attach a file, Model as a submenu, and Temporary
  chat as a one-line switch. No other chat settings control is on the page.
- No line from the Inbox under the headline. Nothing writes one.
- Quick nav is a plain row of icon and word under the composer: Yesterday,
  Tasks, Calendar, Bookmarks, People, Places. Its purpose is to show what the
  app has. It is the same for everyone and is not edited. It is separate
  from pins: a pin is a thing a person made, and quick nav lists places.

## The designer's choices, not confirmed

- The last button in the composer is a microphone while the field is empty
  and send once it has words. The owner asked for dictation here and has not
  ruled on this form.
- The plus in the New row stays still when the menu opens.
- Recents stays in time order, so dragging inside it does not reorder it.
- A project in the sidebar lists only its chats and pages.
- Only active projects are listed.
- The detail pass on the board: a press state on everything, lists that fold
  by height, a new item that arrives lit and settles, a new project named in
  place, New showing its key command once after the menu is used, a caption
  under quick nav on hover, a dashed edge on a temporary chat's field, and
  the keys 1 to 4 in the New menu.
- Quick nav's hover captions. Check each against the app before it ships.

## Rejected on sight

Do not bring these back: quick nav as glass pills, outline pills, tiles, a
serif line above the composer or one full-width bar; an Edit control that
appears on hover; a hover background that glides between items; fading the
other items on hover; a light that follows the pointer; a hover shadow on the
composer; a settings icon in the composer; the model's name shown beside the
headline.

## What the code has today

- The doors are `DOORS` in `apps/web/src/lib/stores/sidebarDoors.svelte.ts`:
  Create, Inbox, Tasks, Pages, Wiki, Bookmarks. A person's saved door
  arrangement names doors by id.
- The lists are in `components/sidebar/panels/HomePanel.svelte`. A group head
  is 22px tall with a label; a row is 32px. Projects' label opens the Projects
  page and a separate chevron folds it. Recents ends with "See all" when more
  exist than fit. The sidebar does not scroll.
- An open project in the sidebar lists its three most recent items of any
  kind.
- The New menu's items and key commands are in `lib/utils/newActions.ts`. The
  same menu holds Today, Yesterday, Browser and Go to, which need another
  place.
- Search is `components/sidebar/SearchModal.svelte`.
- The new chat's headline is `components/chat/home/HomeHero.svelte`, at 28px,
  and the row under the composer is `HomeQuickNav.svelte` beside it.
- The composer has dictation on the Mac and the phone
  (`lib/tauri/dictation`), and in a browser tab (`lib/dictation/browser.ts`).
- The model is chosen in the composer's + menu (`components/chat/modelMenu.ts`).
- Table, Calendar and Map exist only behind the Tasks door. The Inbox draws
  the List alone (`components/tabs/views/InboxView.svelte`).
- The app's own transition from a new chat into a conversation exists. Keep
  it. The one on the board is a stand-in.

## Build order

1. **Section rows. Built 2026-12-02.** Projects and Recents are rows the
   height and type size of an item row, and the label reads Recents. The Projects row
   opens the Projects page and its chevron folds. The Recents row still
   folds; it opens all recents in step 2. In the open sidebar every row, head
   or item, takes a fill on hover, as the board draws; the rail takes none.
2. **Doors. Built 2026-12-02.** The doors are New, Search, Inbox and Wiki.
   The Inbox has the Table, Calendar and Map; beside the Calendar and the
   Map its list is every task, arranged, as on Tasks. `/recents` lists
   every chat and page, and the Recents row opens it; "See all" is gone.
   `/tasks`, `/page` and `/bookmarks` still open from the New menu's Go to
   and from search. The phone's bar keeps Tasks and Pages. New still opens
   the old menu, which is step 3. The search glass in the sidebar's header
   is gone.
3. **New menu. Built 2026-12-02.** Four rows, Chat, Page, Task and Project,
   each with its key command. It opens as wide as the New row and on Chat,
   so New then Enter makes a chat. The rest of the sidebar fades while it
   is open. It is the app's shared menu, so it has that menu's look and
   keys; the board's solid icons on hover and its 1 to 4 keys are not in.
   Today, Yesterday, Browser and Go to were never in this menu: they are
   in the tab strip's + menu, which is unchanged and still says "New chat".
   The temporary chat is in that + menu until step 4. New and Search now
   sit together with no gap, at the owner's word.
4. **Composer. Built 2026-12-02.** On a computer a new chat's composer is
   one row with round ends, and the plus is on the right beside the last
   button. It grows to two rows when the text wraps. The plus menu holds Add
   files, Add photos, Model as a submenu, and Temporary chat as one row
   with a check. The model chip is gone. The temporary chat left the tab
   strip's + menu and is still found in search and on its key command. On
   the Mac the last button is the microphone while the field is empty, and
   its icon turns into send once there are words. A browser tab does the
   same with the browser's own speech recognition, where it has one, and
   the button is a stop while it listens, with a ring leaving it, four
   bars at the start of the field and "Listening" as the placeholder. On a
   computer the last button is a circle. The composer's text is 16px.
   The @ and / menus each have a title, "Add context" and "Skills".
   The phone's composer is unchanged.
5. **New chat. Built 2026-12-02.** The headline is 28px on a computer and
   sits 20px above the composer, which is centered on its one-row height.
   Quick nav is a row of icon and word 12px under the composer: Yesterday,
   Tasks, Calendar, Bookmarks, People, Places. Each opens its place in a
   tab. Calendar opens Tasks in its Calendar view. The row is not on the
   phone, whose bar already names places, and not on a temporary chat. The
   board's hover captions are not in.
6. **Pins and drag and drop. Built 2026-12-02.** Pins are the first rows
   of Recents, in your order, each with a filled pin at its end. Under
   Recents' Chats or Pages filter only the pins of that kind show. A
   Recents row dropped among the pins is pinned where the line shows. A
   pin dragged among the pins moves. A pin dropped lower in Recents is
   unpinned, and Recents lists it again by its own date. A row or a pin
   dropped on a project is filed there, as before. Dropped on the Projects
   row it opens the New project dialog, and the new project starts with
   it. With no pins the first one is made from a row's menu. The collapsed
   sidebar does not show pins, since it does not show Recents. The drags
   were run with scripted drag events in a browser, not by hand.
**Top row. Built 2026-12-02.** The ∴, "Virtues" and a chevron open the
   server menu: the owner's first name and "server", with the server's
   version under it (it opens Updates), then Settings, Sources, Devices and
   Help. Search and Hide the sidebar are icons at the row's end. The ∴ and
   the name are in the rows' grey, the dots are r 2.5 rather than the app
   icon's 3, and the ∴ stands on the icons' column. Search left the doors.
   The Settings row is gone from the open sidebar and from the rail. In
   the Mac app the ∴ is a square before the two icons, which was not run.
7. **Dots. Built 2026-12-03.** Migration 0159 adds `app_project_seen` and
   `app_inbox_seen`. A project summary carries `has_unseen`: tracking is on
   and something not filed by you came in after you last opened the page,
   which `POST /api/projects/:id/seen` records. The Inbox dot is worked out
   in the app (`stores/inboxDot.svelte.ts`) from your server's items, by the
   Inbox's own keys: notes, questions, suggested projects and changes, and
   messages waiting on you. Your own tasks and what your server needs to
   keep running do not count. Opening the Inbox sends the keys showing
   (`PUT /api/inbox/seen`); before the first look, what shows is taken as
   seen. The sidebar reads the lists again every five minutes while the
   window is in front. Both dots also show in the rail. The server's rules
   have tests; the dots were seen in a browser with their data forced on,
   not against a server running the new migration.

## Not drawn

Dark, the phone, a long project list, a message that wraps, and a first day
with nothing in Projects or Recents. Draw the empty sidebar before
step 1, since it decides whether an empty section shows at all.
