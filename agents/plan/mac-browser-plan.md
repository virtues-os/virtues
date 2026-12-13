# Mac browser plan

**Status:** proposed 2026-12-11 and audited against the code the same day.
Slices 1 and 2 are built on `wave` and checked in a test build on
2026-12-11; the camera and microphone in a signed build, and Clear history
against a server that has its route, are not checked yet. Slices 3 to 7 are
built on `wave` on 2026-12-11 and build, and none has been tried in the app
yet. The decisions are made.

The Mac app's browser today is one `WKWebView`. It holds one page, has no
tabs, no history of its own, no find, no downloads, no extensions and no
password fill ([record/browser.md](../record/browser.md)). This plan turns it
into a browser a person can use all day. It also adds a way to keep a piece
of any page, with why you kept it and which project it belongs to, with no
browser extension.

## What the owner asked for

- 2026-12-11: keep a piece of anything on the web from inside the app, such
  as "the second to third minute of this video because I like what they
  say", design motifs for their own style, or advice for a project. "Through
  the app, no extensions. Make Virtues a browser essentially."
- 2026-12-11: "We absolutely want history."
- 2026-12-11, on where saved passwords live: "server secrets table for the
  vault."
- 2026-12-11: Touch ID before a saved password is filled ("Yes, add Touch
  ID"), which the owner then tried with a real touch.

This browser is the one the person uses. The assistant browses in the
server's browser (`box-browser-plan.md`, decision 2:
the Mac's `WKWebView` is kept and is never driven by the assistant).

## What the spike measured

A spike outside the repo built this on 2026-12-11: a Tauri window with a
Swift static library linked through `swift-rs`, which owns every page as a
native `WKWebView` and talks to the web UI in JSON. Everything below ran on
the owner's Mac.

| Piece | Result |
|---|---|
| Tabs, back and forward, find in page, downloads, camera and microphone prompts, file pickers, `target=_blank` | 23 checks, all pass |
| A palette (⌘K) drawn over a page | The page is swapped for a snapshot while the palette is open, about 50 ms. A native view always draws above the app's HTML. |
| A clip bar (⌘D) over a playing video | A transparent second `WKWebView` above the page, so the video keeps playing |
| Extensions through DuckDuckGo's `WebExtensions` package (Apache-2.0) | uBlock Origin Lite and Dark Reader install from the Chrome Web Store and run; their popups open as native popovers |
| Memory | About 210 MB for a heavy site. 32 tabs used 6.7 GB, one WebKit process per tab. |
| Suspending a tab | `interactionState` frees the process. It comes back in about 225 ms with scroll position and back history. |
| Saving and filling passwords | 18 checks pass. The fill script runs in its own content world; the page cannot see it. The app's UI only ever gets site and username. |
| Sign-in popups (`window.open` with a size) | A small native window over the app; the opener gets the result through `postMessage` |
| Touch ID before a fill | Asked on every fill; cancel fills nothing; a real touch filled the form in 3.7 s |
| Passkeys | Blocked. WebKit reports no platform authenticator, and creating one fails with `NotAllowedError` until Apple grants the web browser entitlement. |

What the spike left out: real third-party sign-ins, forms split across two
pages, forms in frames, password generation, DuckDuckGo's own autofill, and
history beyond a local file.

## Already decided

1. **The vault is the server's `credentials` table.** The rows already
   exist: Drive → Passwords stores logins as kind `login`, with site and
   label in plain columns and username, password and notes sealed
   (`virtues-core/src/api/passwords.rs`). The reveal route needs the app's
   owner proof. The browser reads and writes the same rows, so a login saved
   in the browser shows in Passwords, and the server's browser can fill from
   it later.
2. **History is on by default.**
3. **Touch ID before every fill.** `LAContext` with
   `.deviceOwnerAuthentication`, which falls back to the Mac's password where
   there is no sensor. It needs no entitlement.
4. **The Mac browser is the person's.** The assistant never drives it (box
   browser decision 2).
5. **Web pages are main items in Recents.** The owner on 2026-12-11:
   "Pages in Recents." Each open web page is a row in the sidebar's
   Recents, and picking it shows the page in the main view, as a chat or a
   page does. A page that goes quiet moves to Earlier and is suspended, so
   it releases its memory and comes back where it was left. The side pane
   can still show one web page beside a chat, for a citation or a link
   opened from it. This replaces the shell's one Browser tab in the side
   pane ([design.md](../build/design.md), under Tabs).

## The shape

- **A Swift core inside the Mac app.** A Swift package, built as a static
  library and linked into `virtues-app` with `swift-rs`. It owns the pages,
  the extension host, autofill and downloads, and sends events to the web UI.
  It replaces the single view in `browser_host.rs`. The app has no Swift
  today, so `release-mac.yml` gains a Swift build step, and DuckDuckGo's
  packages are pinned by version from their public repository (the spike
  read them from a local checkout). The code that lets the
  assistant drive that view goes when box browser slice 2 ships, as that
  plan already says. Swift, because DuckDuckGo's packages are Swift and
  WebKit's newer APIs (`interactionState`, `WKWebExtension`) are easier from
  Swift than through `objc2`.
- **The web UI draws everything that is not the page.** The tab list,
  address row, find bar, permission prompts, fill and save offers, and
  history are Svelte. Anything that must sit over the page uses one of the
  spike's three methods: snapshot and hide, a transparent overlay view, or a
  native popover or panel.
- **History goes where Safari's already goes.** The Swift core writes each
  visit to a small history file of its own in the app's Application Support
  folder. The collector that ships inside the Mac app
  (`binaries/virtues-collector`, built from `apps/mac-source`) reads it as one
  more browser in `BrowserMonitor`, with `browser = "virtues"`, and sends it
  through its queue to the `mac_ingest` skill, which writes
  `data_activity_web_browsing`. `sessionize::browsing` cuts those visits into
  runs like any other browser's, so a page read in Virtues shows in the day
  and in search with no new table, no new route and no Full Disk Access. The
  collector already queues while the server is unreachable. The app itself
  has no route to `mac_ingest`; the collector authenticates with its own
  device key.
- **A clip is a saved link with a piece and a reason.** It is a bookmark
  record (`data_content_bookmark`, [record/bookmarks.md](../record/bookmarks.md)).
  The sentence about why goes in the existing `note` column, which the
  bookmark page already edits (`update_bookmark_note_handler`). What was
  kept is new: a time range for video or audio, a text selection, or a
  region of the page as a picture. It goes in `metadata` first, and in
  columns once its shape settles. The project it belongs to is a link through
  `wiki_refs`, made by the person or proposed by `semantic-resolution` as
  for any record. The exact shape waits on decision 3.
- **Quiet pages release their memory.** A web page that moves to Earlier
  in Recents is suspended with `interactionState` and restored when picked. The person
  does not see this, apart from a short reload.

## What each persona gets

- **The narrative seeker** keeps what moved them while they read or
  watched: the minute of a talk, a passage, a picture, with their own
  sentence about why. Those land in their day and in the project they meant
  them for, so the record of what they were thinking about is complete.
- **The quantified self** gets their browsing as records in their own
  server, searchable and counted like any other source, from a browser that
  does not report it anywhere else. Their passwords live in their own
  server.

## Security

- Passwords reach the Mac only after Touch ID, through the reveal route
  (`GET /api/passwords/:id/secret`) and its owner proof. Each fill writes a
  `password_revealed` row, as opening a login in Passwords does. The Mac keeps no copy; it fetches, fills and drops the
  value.
- The fill script runs in an isolated content world. The page cannot call
  it, read its message channel or see the values before they are typed into
  the fields.
- A fill is offered only for the exact origin saved. A login saved for
  `https://example.com` is not offered on `http://example.com` or on a
  subdomain unless the person saves it there.
- The web UI never receives a password. Events carry site and username.
- Extensions get only the permissions they ask for, shown to the person
  before install. The spike approved every request; the real app asks.
- No model reads the page through this browser. Clips send the server what
  the person chose to keep.

## Slices

1. **The Swift core and pages in Recents.** The package, its link into
   `virtues-app`, a web page as a main item in Recents, back and forward,
   find, downloads, permission prompts and popups.
   Replaces the single view for the person's own browsing. Done when the
   spike's 23 checks pass in the app.

   Built on `wave` 2026-12-11 (`WebPageView`, `WebBar`, `stores/webPages`,
   `src-tauri/browser-core`). Checked in a test build: back and forward
   through the site first, ⌘F, downloads into ~/Downloads with numbered
   names, camera and microphone prompts allowed and refused, `target=_blank`
   links as new pages in front, sized `window.open` popups as small windows,
   alerts, a page that closes itself returning to its opener, and pages
   coming back after a restart. In the main view the header is the
   browser's one row, address and all, and the page fills the card under
   it (design.md, "Action toolbar"); beside it, the side toolbar holds the
   address. App menus draw
   over a page by snapshot and hide (`freeze`). The camera and microphone
   need the usage strings and entitlements added with the slice, which only
   a signed build exercises.
2. **History.** The history file, the collector reading it as one more
   browser, a history list in the browser, and Clear history, which deletes
   the visits through `api::deletions`; the runs are re-cut from what is
   left. Clear history also empties the local file before the collector
   reads it again.

   Built on `wave` 2026-12-11. The app writes `browser-history.sqlite`
   from Rust (`web_pages/history.rs`), and the collector reads only the
   released app's copy. The list is on a new web page (⌘T or ⌘Y), filtered
   by what you type in the address. Clear history offers the last hour,
   today or all, and clears only the Virtues app's own visits on your server
   (`/api/web-history/clear`). Typing in the address of an open page lists
   up to six matching pages from your history under it, picked with the
   arrow keys.
3. **Passwords.** Save and fill against the server's `login` rows, Touch ID
   before fill, sign-in popups as small windows. Done when the spike's 18
   sign-in checks and 5 Touch ID checks pass against a dev server.

   Built on `wave` 2026-12-11, not tried in the app. The core's script
   (`Passwords.swift`) and Rust (`web_pages/logins.rs`) do it; the server
   needed no change. The offer to save or update shows in the page's row,
   a sign-in window's in its opener's. A sign-in that asks for the email on
   one page and the password on the next is handled: the first page offers
   the username alone, with no Touch ID, and the password page offers only
   that account and saves the password under it. A form inside a frame
   belongs to the frame's own site: it is offered, saved and filled for
   that site, the popover names the site when it differs from the page's,
   and the fill goes only into that frame while it is still on that site.
4. **Clips.** ⌘D over any page: the piece, an optional sentence, a
   proposed project (decision 2), kept as a bookmark (decision 5).

   Built on `wave` 2026-12-11, not tried in the app. ⌘D keeps the selected
   words, else the last minute of the video or audio playing, else the page.
   Each piece is a bookmark of its own (`bookmark_type` `piece`,
   `metadata.piece`) whose URL opens at it. The row proposes the project
   you last kept into. The owner picked how it shows (2026-12-12): its own
   words in quotes, or the page and the minutes kept, on the day page and in
   a project, where the words are in the reading serif over the page and your
   reason; in Bookmarks the page's row carries them in its muted line.
5. **Suspending quiet pages** as they move to Earlier.

   Built on `wave` 2026-12-11, not tried in the app. A page is suspended
   after 30 minutes off screen rather than at Earlier, which waits a day:
   memory runs out sooner than that.
6. **Extensions.** Chrome Web Store extensions, behind a setting first.
   DuckDuckGo's privacy blocklists are under a non-commercial license and
   are not used.

   Built on `wave` 2026-12-11, not tried in the app, on WebKit's own
   `WKWebExtensionController` (macOS 15.4) instead of DuckDuckGo's package,
   which would have been a large remote dependency. Settings → This Mac has
   the switch, which starts off, and a field for a store address. A native
   dialog shows what an extension asks for before it is added, and later
   requests are refused. A popup is a native popover.

   Added 2026-12-12, not tried in the app: each extension has a button of
   its own in the row with its icon and badge for the page on screen (up to
   four; past that the rest share a menu), sent again whenever they change.
   A Chrome Web Store page offers Add to Virtues in the row, which turns
   extensions on if they are off, and Settings links to the store. Updates
   are checked at start and once a day: one that asks for nothing new is put
   in place quietly, and one that asks for more waits in Settings as
   "Update to X" until you agree in the same dialog.
7. **Default browser and passkeys.** Web links can open in the app as the
   default browser; passkeys switch on after Apple grants the browser
   entitlement (decision 3).

   Default browser built on `wave` 2026-12-11, not tried: the Info.plist
   declares web links and HTML documents, which macOS needs before it
   lists an app as a browser; a link or an HTML file opened that way becomes a web page,
   and Settings → This Mac asks macOS to make Virtues the default.
   Launched as the default browser with no link to open, the app starts on
   a new web page with the cursor in its address, as Apple's criteria for
   the entitlement ask; a reload does not open another. Apple's request was
   sent 2026-12-11 (App ID `com.virtues.desktop`, registered that day).
   Passkeys
   need no code: WebKit offers them once the signed app carries
   `com.apple.developer.web-browser.public-key-credential`, which goes into
   `entitlements.plist` only after Apple grants it, since a signed app
   with an entitlement it was not granted does not launch.

## Decisions

Decided by the owner on 2026-12-11, choosing from offered options:

1. **The fill offer is a native popover at the username field**, as
   Safari's is, so it works the same in a sign-in popup window.
2. **Keeping a piece asks for little.** ⌘D keeps the piece at once; a line
   for why is offered and may stay empty; a project is proposed and can be
   changed.
3. **Default browser support is built now, and the owner applies for
   Apple's web browser entitlement.** Passkeys stay off until it is granted.
4. **Extensions ship behind a setting that starts off.** The owner asked
   for slices 3 to 7 together.
5. **A kept piece is a kind of bookmark.** No new word: it is a bookmark
   (`data_content_bookmark`) that holds a piece and a why, and it shows
   under Bookmarks. "Clip" in this plan means that.
