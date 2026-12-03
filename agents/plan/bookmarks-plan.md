# Bookmarks — what is still open

The design and everything built is recorded in
[`../record/bookmarks.md`](../record/bookmarks.md). Section 1 was written
against the code on 2026-11-24 and checked again on 2026-12-01; the rest was
checked on 2026-09-29.

## 1. Redesign the room and the bookmark page

Slices A to F are built (2026-11-24) and merged to `staging`. The room is
[`BookmarksView.svelte`](../../apps/web/src/lib/components/tabs/views/BookmarksView.svelte),
and the layout rule is `apps/web/src/lib/bookmarks/shape.ts`.

### What each persona gets

- Narrative seeker: their note shown as their own words, and search that
  matches what they remember.
- Quantified self: little changes, and nothing gets worse.
- Tech prosumer: a picture on every card that has one.
- Recovery: no counts on the filters, no "Not read yet", no backlog line.
- Data sovereign: every picture is a Drive copy, so none is loaded from a
  platform's servers.

### Decided on the board

- **One layout rule for every card.** The headline is the first of: title,
  post text, picture, address. A picture above a title is a cover, and a
  picture under post text is an attachment. Synced posts whose picture is the
  content (Instagram) show author, picture, then caption; the owner confirmed
  this on 2026-11-24 ("confirm instagram picture first"). A domain is never a
  headline. Posts lead with their text even when they have a title.
- **The room.** Search is the widest control, with Wall and List and source
  chips that carry no counts, since design.md bans counts.
- **The card and the page.** No read-state label. Short links never show.
  Tags stay read-only.
- **Removed:** the Table and Cards views, the kind, type and read-state
  filters, the shelf status line and the always-open note textarea.

### Slice F and the traps behind it

- **Pictures are Drive copies.** `bookmark_media::keep_remote_pictures` copies
  up to 25 remote pictures a run and retries a failed link a week later. No
  SVG is kept, since an SVG served from the box's own address could run
  script.
- **Page facts and link previews** come from
  `virtues-core/src/bookmark_facts.rs`, with no model call. Every new field
  is in `metadata`.
- **Filters go by door** (`DOOR_SQL` in `api/bookmarks.rs`), since an iPhone
  share from Instagram has `source_platform = 'instagram'`. An unknown
  platform is filed under Browser, so a new door needs its own case.
- **Open** goes through `openWebLink` for an http or https address only: a
  browser can sync a `javascript:` bookmarklet.

### Left

- **Posts synced before slice F** have no links, picture or author name in
  `metadata`, because a sync stops at the newest post it saw last time. Clear
  `newest_id` in the X or Instagram source's config so the next run walks the
  timeline again (up to X's cap of about 800).
- **`agents/build/privacy-boundary.md` has no row for bookmark enrichment.**
  The image pass sends pictures to the Omni slot, and the box fetches saved
  pages, the pages posts link to, author pictures and site icons from their
  own servers.
- **Duplicates.** A post saved in the browser and the same post from X sync
  have different addresses and show twice. Merging them is a data decision.

## 2. Wire the iOS share extension

The extension (`apps/web/src-tauri/gen/apple/ShareExtension/`), the app-side
drain (`ShareInbox.swift`) and the box arm (`ios-ingest/src/bookmark.rs`) are
built. The App Group and the app's application-groups entitlement were done
on 2026-10-07. The extension is in no Xcode target. In order:

1. Add the target by editing the project in place — **never by running
   `xcodegen generate`**. Measured 2026-09-23: regenerating drops five
   Tauri-merged `Info.plist` keys (Bluetooth — BLE onboarding crashes without
   it — HealthUpdate, camera, photo library, icons) and rolls the version
   back. Review a diff containing the extension and nothing else, and mirror
   it into `project.yml` only so the spec stays accurate.
2. Stamp the extension's version from the app's at build time. As written it
   reads `$(MARKETING_VERSION)`, which the project does not define, and it
   must equal the app's or upload fails.
3. Release the box first. An app with the extension talking to a box without
   `externalize_images` loses screenshot-only shares while reporting success.
4. On a real phone, measure how long a shared link and a screenshot take to
   reach the box. That number decides whether a wake-the-app workaround is
   warranted.

## 3. `data_content_post`

Own posts are authored content and fit neither `data_content_conversation`
(role is constrained to AI-chat values) nor `data_communication_message` (a
public post is addressed to no one). Proposed: `post_type` (post | reply |
repost | quote), `text`, `url`, `conversation_id`, `in_reply_to_id`,
engagement in `metadata`. Settle the shape before the migration; every future
social source lands in it.

## 4. Smaller items

- **Video and audio enrichment.** The duration tiers in the record are
  decided; nothing claims video or audio rows yet.
- **Colour search.** Needs dominant colours stored as hex per bookmark, with
  no model. The image pass writes `style` prose only.
- **Enrichment budget in Settings.** The daily cap is
  `VIRTUES_BOOKMARK_ENRICH_DAILY_CAP` only.

## 5. Browser extension auth

Webhook auth accepts only a paired device's key, which a browser extension
does not have. The likely path is a handoff to the Mac collector over native
messaging, as the share sheet hands data to the app.
