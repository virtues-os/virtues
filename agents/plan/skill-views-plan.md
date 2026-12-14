# A site becomes a skill with a view

**Status:** Decided 2026-12-13. Slices 1 to 6 are built on `wave`
(2026-12-14) and slices 7 and 8 are not. One condition of slice 2 is open:
the first load of the Skills page with twelve views has not been measured.
The owner asked for the plan
that day ("Write the plan") and answered its eight decisions the same day.
Three independent reviews then checked the plan against the code, and this
version carries their corrections: the page block could have been deleted
by an app on an older build, the API has to stay additive, the stored names
are rewritten at server start instead of by migration, and about twenty
places the first version missed are listed. The owner answered the four
questions the reviews raised the same day, and nothing is open. The plan
was checked against the code again on 2026-12-14.

The app has three words for one thing. A folder with a `SKILL.md` is a
skill, and the server calls it a site when it has a view and a server task
when it runs a program. This plan removes the first of those words. What
people called a site is a skill that has a view. Server tasks follow in
[server-tasks-plan.md](server-tasks-plan.md).

## What the owner asked for

On 2026-12-12 and 2026-12-13, in his words:

- "why do I feel like theyre all the same primitive"
- "maybe we rm the idea of sites and just make them 'skills w views' /
  frontend and fix the skills overview page accordingly?"

He first asked whether sites, skills, MCP, plugins and sources should sit
under one "Apps" door. That was set aside in the same conversation: the
Skills door already lists every skill, sources add an account that skills do
not have, MCP is an outside agent reading the server, and browser extensions
belong to the browser.

## Decided

The owner answered all twelve on 2026-12-13, eight before the audit and
four after it. His answer is quoted as he picked it.

1. **The word for the front end:** "View". A skill's page reads View beside
   Options, and the page editor's insert menu says Skill view.
2. **The Skills page:** "Views first". Skills with a view are listed before
   the rest.
3. **The background picker's heading:** "From your skills".
4. **The address:** "Yes, /skill/ for all". `/site/<name>` keeps opening.
5. **Server tasks:** "Fold them in too". They become skills as well, in a
   plan of their own.
6. **The stored names:** "Rename them too".
7. **Releases:** "One release".
8. **The code's name for the front end:** "Yes, as the last step". It
   becomes view everywhere.

After the audit he answered four more:

9. **The block in a page:** "Rename it now". The stored name changes in
   this release, behind the fix in slice 1. An app that has not reloaded
   since the update is told "Update the app to open it" on a page with a
   skill view and on any page edited since. After a rollback those pages
   cannot be edited until the server is updated again.
10. **Saved looks:** "Rename them now". A look that uses a skill's view as
    its background is renamed with the other stored names. The stored
    spelling is one that an app on an older build keeps ("The stored
    names").
11. **A skill that needs you:** "Needs you, then views". The ones that need
    you stay first on the Skills page, then skills with a view, then the
    rest.
12. **The word, given that the app already uses it:** "Keep View". The
    Inbox's switch between List, Table, Calendar, Graph and Map is named
    View for a screen reader, the built-in How to use page calls those
    layouts views, and the page editor has "View as markdown". So the word
    is never shown bare where it could be read the other way: "Skill view"
    in the page editor and on Shared links, "View" only on a skill's own
    page.

## What the code had before the build

This section and its tables describe the code on 2026-12-13, before slices
2 to 6. A file that slice 6 renamed is given under the name it has now.
The Slices section says what each slice changed.

### One row, and the kind is worked out

- `kind_of(has_view, runs_program)` in `virtues-core/src/scheduler/skills.rs`
  returns `site` when the folder has a view, `server_task` when it runs a
  program, and `skill` otherwise. A view wins: a folder with a view and a
  program is a site. Nothing stores the kind.
- Whether a folder has a view is a file: `view.html` beside `SKILL.md`, or
  the older `face/` folder (`view_in` in
  `virtues-core/src/server/skill_views.rs`).
- The skills API sends both facts for each row: `kind` and `has_face`
  (`virtues-core/src/server/api/skills.rs`). The setup tool reports
  `has_view` (`virtues-core/src/tools/skill_setup.rs`).
- The web app already decides most things from `has_face`: whether a card
  shows a live shot (`SkillCard.svelte`), and whether a skill's page shows
  its view (`SkillDetailView.svelte`).
- The web app reads `kind === 'site'` in five places: `isPlainSite` in
  `lib/skills/kind.ts`, `skillsStore.sites` in `stores/skills.svelte.ts`,
  the background picker's own list in `stores/background.svelte.ts`, the
  line under a card in `SkillsView.svelte`, and the delete dialog.
  `lib/skills/routes.ts` uses `site` as the address word for anything that
  is not a skill or a server task.
- Two rules read `kind === 'skill'` and so depend on a view being some
  other kind: `cameWithServer` (the Virtues list) and `neverRuns` (a skill
  whose page is only its text), both in `lib/skills/kind.ts`.
- No skill that ships with the server has a view.

### Where a person sees the word, and what it will say

The owner picked "View", "Skill view" and "From your skills". The rest of
the right-hand column is this plan's wording.

| Where | Today | After | Code |
|---|---|---|---|
| The switch on a skill's page | Site, beside Options | View, beside Options | `SkillPageSwitch.svelte` |
| A skill's page before its first view | "No dashboard yet. It's set to make one and hasn't yet." | "No view yet. It's set to make one and hasn't yet." | `SkillDetailView.svelte` |
| Right-click on a card | Open site | Open | `SkillsView.svelte` |
| The line under a card | "Refreshed …" or "Made …" for one with a view, never its `/name` | chosen by what the skill does (see "The Skills page") | `yoursLine` in `SkillsView.svelte` |
| A tab's label before the name loads | Site | Skill | `lib/tabs/registry.ts` |
| Search: a result's noun | Site | Skill | `RECENT_KIND_LABEL` in `lib/sidebar/recents.svelte.ts`, which `lib/search/results.ts` reads |
| The delete dialog | "Delete site", "This removes the site and can't be undone." | "Delete skill", "This removes the skill and can't be undone." | `DeleteSkillModal.svelte` |
| What a chat made | Site | Skill | `chat/about/inThisChat.ts` |
| The line while the assistant works | "Setting up a site" | "Setting up a skill" | `chat/state/toolPresentation.ts`, `lib/skills/words.ts` |
| The page editor's insert menu | Site | Skill view | `lib/document/commands.ts` |
| The block's menu, handle and drag chip | "Remove site", "Site height", "Site" | "Remove skill view", "Skill view height", "Skill view" | `SkillNode.svelte`, `document/drag-handle.ts` |
| The page editor's two messages | "You have no site to show in a page yet. Ask for one in chat.", "Couldn't load your sites" | "None of your skills has a view to show in a page yet. Ask for one in chat.", "Couldn't load your skills" | `DocumentEditor.svelte` |
| The background picker | "Your sites" | "From your skills" | `BackgroundPicker.svelte` |
| The background button | "Your site", "One of your sites" | "Your skill", "One of your skills" | `BackgroundControl.svelte` |
| A view that did not load | "Your server couldn't load this site: …", "Your server couldn't load your background site: …" | "Your server couldn't load this view: …", "Your server couldn't load the view behind your background: …" | `SkillViewFrame.svelte`; the server's "skill has no face" became "skill has no view" in `skill_views.rs` |
| Shared links | "A site, shared", "Every page, chat or site you've shared.", "Share a page, a chat or a site, and the link appears here." | "A skill view, shared", "Every page, chat or skill view you've shared.", "Share a page, a chat or a skill view, and the link appears here." | `SharedLinksView.svelte`, `DataSettings.svelte` |
| The share sheet | "1 site or file stays on your server." | "1 skill view or file stays on your server." | `ShareSheet.svelte` |
| What the assistant can do | "Make sites and skills", "Builds sites and skills, and edits them." | "Make skills", "Builds skills, with a view when you ask for one, and edits them." | `CapabilitiesSettings.svelte`, `settings/changes.ts`, `api/capabilities.rs`, `api/settings_draft.rs` |
| Keys | "What your sites and tasks sign in with", "Add one when a site or a task asks for it.", "as the site or task names it." | the same sentences with "skills" and "skill" | `DataSettings.svelte`, `KeysView.svelte` |
| An agent key's page | "Sites, skills and tasks" | "Skills and tasks" | `DeviceView.svelte` |
| Server tasks | "One-time tasks and sites that already ran.", "Pick up site, task and skill folders…", "Tasks and sites sign in with the keys…" | "One-time tasks and skills that already ran.", "Pick up skill folders…", "Tasks and skills sign in with the keys…" | `ServerTasksPage.svelte` |
| The card of the skill that writes skills | "Write a new skill or site with Virtues, or change one." | "Write a new skill with Virtues, or change one." | `skills/new-skill/SKILL.md`, `description` |
| The address | `/site/<name>` | `/skill/<name>` | `lib/skills/routes.ts` |
| A tab that failed to load | "This view didn't load", "Unknown View" | "This page didn't load", "Unknown page" | `tabs/TabContent.svelte` |
| The manual | the glossary's Site entry and its description line, "Use one of your sites as the background", "your skills and sites" in two places, two planned pages named Sites | reworded after the release (slice 7) | `docs/understand/glossary.md`, `docs/use/backgrounds.md`, `docs/operate/backup-and-restore.md`, `docs/manifest.json` |

The cards on the Skills page carry no Site or Skill label. A card with a
view shows a live shot of it, and one without shows a text tile. The
sidebar's Recents leaves skills out, so no row there changes. The longer
list that search reads holds the skills with a view that you have opened
(`recentRows` in `lib/sidebar/recents.svelte.ts`), and it keeps that rule.
Search takes `site` and `sites` as words for a skill, and keeps taking
them.

A description your assistant already wrote into one of your skills can say
"site", and it shows on that skill's card. Nothing rewrites a person's own
text. The assistant corrects it when it next edits the skill.

### Where the assistant is told the word

- The `skill` tool's description, in chat and on `/api/mcp`: "one with a
  view is a site" (`crates/virtues-registry/src/tools.rs`).
- `skills/new-skill/SKILL.md`: its `description`, "A skill with a view is a
  site. Call it a skill or a site when you talk to them.", and the path
  "Settings, Appearance, Background, Your sites".
- Two server strings a person or an agent can read: the `skill check`
  help in `virtues-core/src/cli/types.rs`, which names `face/index.html`,
  and the first line of the served `virtues.js`.

`skills/AGENTS.md` and `skills/AUTHORING.md` are left out of the server
package (`tools/build-release.sh`), so only an agent working in this repo
reads them. `AGENTS.md` opens by saying "skill" never appears on screen,
which stopped being true when the Skills door was built.

### What is stored with the word

| Store | What it holds | Who writes it |
|---|---|---|
| `app_pins.url` | `/site/<name>` | the app when you pin, and `skill_templates/former_ids.rs` at every server start for a pin at an older address |
| `virtues-pins` in `localStorage` | each device's copy of the pin list, drawn until your server's list arrives | `stores/pins.svelte.ts` |
| A page's content | the node `site`, written `<virtues-site ref="…">` in page text | the editor and the assistant. The name is also written by hand in `crates/virtues-document/src/render.rs` and `diff.rs`, `virtues-core/src/api/publish_page.rs`, and the web's `document/markdown.ts`, `stats.ts`, `views.ts` and `commands.ts` |
| `ui_preferences.background` | `site:<name>` | the background picker, and `former_ids.rs` at every server start |
| `ui_preferences.background_today` | an object `{setting, day, address}` whose `setting` can be `site:<name>` | the picker. `former_ids.rs` compares the whole object to a string, so its statement for this key never matches |
| `ui_preferences.looks[].background` | `site:<name>` inside a look you saved | Settings, Appearance (`lib/appearance/looks.ts`) |
| `virtues-background` in `localStorage` | each device's copy of the setting | `stores/background.svelte.ts` |
| Open tabs in `localStorage` | `/site/<name>` | `stores/window-shell.svelte.ts` |
| Inbox items | `route: "/site/{id}"` | `virtues-core/src/api/attention.rs` |
| Page text and `view.html` | a link or a `virtues.open('/site/<name>')` | you and the assistant |

Visits, publications and files already key on `skill` and the skill's id.
The routes that serve a view already say view (`/view/:skill_id/`).

### The front end had four names

It is a view in the skill's folder (`view.html`), in the setup tool and in
the routes. It was a face in the server module (`faces.rs`, about 30 Rust
files in all) and in `FaceFrame.svelte`, until slice 6 named them
`skill_views.rs` and `SkillViewFrame.svelte`. It is a site in `kind`, and
was one in the strings above. One sentence on a skill's page called it a
dashboard.

### "Site" also means a website

Passwords, browsing history, bookmarks and the Mac browser's bar all use
"site" for a website you visit or sign in to (`PasswordsView.svelte`,
`BrowsingView.svelte`, `WebBar.svelte`, `virtues-core/src/api/passwords.rs`).
A record's card even has the same menu item, "Open site"
(`RecordCard.svelte`).

### "View" is on screen already

- The Inbox's switch between List, Table, Calendar, Graph and Map has the
  accessible name View (`InboxView.svelte`). A screen reader says it, and
  it is not printed. Bookmarks and the data dashboard have a switch with
  the same name, and the built-in How to use page calls the Inbox's
  layouts views (`virtues-core/default-pages/how_to_use.md`).
- The page editor has "View as markdown" (`DisplaySettingsPopover.svelte`).
- Any tab that failed said "This view didn't load" (`TabContent.svelte`).
  Slice 2 made it "This page didn't load".
- Toasts have a button that says View (`utils/toasts.ts`).

### How an app gets its web build, and what a block it cannot read does

- A device runs the web build its server serves
  (`apps/web/src-tauri/src/web_bundle.rs`). The build inside the Mac or
  iPhone app is the fallback for a server that serves nothing it can use.
  A new build is fetched when the app comes to the front and takes effect
  at a reload while the app is hidden
  (`apps/web/src/routes/(app)/+layout.svelte`). So an older build runs for
  at least one session after a server update, and for days in a window
  that is never hidden or a browser tab that is never reloaded.
- A page's editor deletes any block it cannot read from the shared
  document, for every device, when it opens the page
  (`apps/web/src/lib/document/skew.test.ts`).
- The guard against that is the page's stamp. The page socket refuses a
  client whose format version is below the page's, and that app says
  "Update the app to open it" (`bind` in `virtues-core/src/server/yjs.rs`,
  `apps/web/src/lib/yjs/socket.ts`).
- The page format renames a node through `formerly`. An element stored
  under a former name is read as the current node, and the server writes it
  back under the new name when the page loads (`put_back_in_contract`,
  called from `doc_from_tree_state`). A page nobody opens keeps the old
  name, so a former name is read for good.
- Until slice 1 of this plan the write-back did not raise the stamp. Only
  an edit by a newer client or by the server did. So after a rename, a page
  that was only opened held the new name under the old stamp, an older
  client was allowed in, and its editor deleted the block. Version 4, which
  renamed `applet` to `site`, shipped with that gap, and the releases
  through `v0.2.2` have it.

### The API only grows

`virtues-core/src/api_version.rs` states the rule: response fields are
added and never removed or retyped, and a rename keeps the old name as an
alias. `API_VERSION` is 28 since slice 4, which added `has_view`.

## The shape

### The words

- A **skill** is something your server does for you the same way each
  time. It can follow written instructions, start on a schedule or when you
  type `/` and its name, and have a view.
- A **view** is a skill's own screen: a chart, a tracker, a list. You open
  it from the Skills page. It can sit in a page, behind a new chat, or at a
  link you share.
- Nothing is called a site. A skill that only shows something is still a
  skill: "a skill that shows your sleep".

Which word a string uses:

1. The thing is a skill wherever it is listed, found, deleted or made.
2. "View" names the front end only where the front end is what you act on:
   the switch on a skill's own page, the block in a page, a shared link,
   the background.
3. Away from a skill's own page it is written "skill view", because "view"
   alone already names a layout in the Inbox.
4. Where a noun is optional, the string uses the skill's own name.

A skill keeps its name, its address and its page when it gets a view. Its
card changes from a text tile to a live shot and moves up the Skills page.

Setup can write a view and nothing removes one today
(`virtues-core/src/tools/skill_setup.rs`), so a skill does not lose a view
except by deleting its file by hand.

### The Skills page

The page already draws every skill as one grid. What changes:

- **Order under Yours:** the skills that need you, then the skills with a
  view, then the rest. Inside the last two groups the ones that are on come
  before the ones that are off, and each run is by name. Before slice 2
  it was the ones that need you, then on, then off.
- **Order under Virtues:** skills with a view, then the rest, each by name.
  Before slice 2 it was by name. No skill that ships has a view yet.
- **The line under a card** is chosen by what the skill does. One that runs
  on its own says when, and how the last run went. One you start says its
  `/name` until a run of it is recorded, and after that the line says how
  that run went (`yoursLine` in `SkillsView.svelte`). One that only shows
  something says when it was made. A skill with a view and a `/name`
  follows the same rule. Before slice 2 its line was chosen by its kind.
- Right-click says Open.
- A skill that came with your server and has a view is listed under
  Virtues. Before slice 2 `cameWithServer` left it out because its kind
  was `site`.
- On a phone the cards have no picture, so the order has no visible cause
  there. Nothing is added for it in this plan.
- A card loads its live shot when it comes near the screen
  (`SkillCard.svelte`). Views first puts every live shot in the first
  screens, so the first load of the page is measured with twelve views
  before the slice is done.

### A skill's own page

- Every skill opens at `/skill/<name>`. `/site/<name>` keeps opening,
  because a link written in a page's text and a view that opens one cannot
  be found and rewritten. The page already corrects its own address after
  it loads, which also fixes a saved tab.
- A skill with a view opens to the view, and the switch reads View and
  Options. What it last made is under Options, in Run history, as it is for
  a site today.
- A skill without a view is unchanged. Its switch reads Skill and Options.
- A skill that only shows something has no switch and no Off, as today.
  `isPlainSite` keeps its rule under a new name: a view, and no prompt,
  program or trigger.
- A skill with a view whose prompt nothing starts keeps showing its view.
  `neverRuns` must check for a view to keep that.

### Chat

- The working line reads "Setting up a skill" whether or not it has a view.
- The assistant says skill, and says view for the front end. When a person
  says "site", it takes that to mean a skill with a view and does not
  correct them.
- A view still opens beside the chat that made it. On a phone the chat's
  own row is the way in, as today.

### Pages, the background and sharing

- The page editor's entry is "Skill view". It lists the skills that have a
  view.
- The background picker lists the same skills under "From your skills",
  the ones you made and the ones that came with your server, without the
  finished ones (`archived_at`). The page editor's list includes those.
- Sharing a skill's view works as it does today.
- Deleting a skill leaves its pin, its block in a page, a background that
  uses it and its shared link behind, as it does today
  (`delete_skill` in `scheduler/skills.rs`). This plan does not change
  that.

### What the server sends

The API stays additive, by the rule in `api_version.rs`:

- The skills API adds `has_view` beside `has_face`, and `API_VERSION`
  goes up by one: 28, unless another change takes that number first.
- `kind` is left as it is, `site` included, because an older web build
  reads it. The plan for server tasks decides what becomes of the field.
- The web app reads whether a skill has a view in one helper
  (`has_view ?? has_face`), reads `kind` only to ask whether it is a server
  task, and stops reading `site`.
- Inbox items the server writes use `/skill/{id}`.

### The stored names

The rewrites run at server start, in the `FOLLOWERS` pass of
`skill_templates/former_ids.rs`, and not as migrations. That pass runs
after the migrations at every start and each statement matches only an old
value, so it also catches a value an older web build writes later. Its own
statements that write `/site/` and `site:` today are changed to the new
spellings in the same commit, or they would undo the rewrite.

- **Pins.** `/site/<name>` becomes `/skill/<name>`, skipping a pin whose
  new address is already pinned. That statement runs before the one for
  `/applet/` pins, so where one skill has a pin under each earlier address
  the `/site/` pin takes the new one. The app also matches a pin by the
  skill's id (`readAddress`), so a pin under either address counts as
  pinned and lights its row. Both rules are in `stores/pins.svelte.ts`:
  `getByUrl` for the pin button (`pins/pinAction.ts`), and `pinIsAt` for
  the four places that draw a pin's row (the pins bar, the sidebar, the
  hidden sidebar's icons and the phone's drawer). `readAddress` gives an
  earlier address as the `/skill/` one, so opening `/site/<name>` finds
  the tab that skill already has. Each device also draws its own last copy
  of the list until your server's arrives, so an old address can show for
  a moment after the rewrite. Matching by id covers that, and the copy
  needs no pass. A tab saved at `/site/<name>` that is not in front keeps
  that address until it is shown, so opening the same skill before then
  opens a second tab, once.
- **The background and saved looks.** `site:<name>` becomes `view/<name>`
  in `background`, in `background_today`'s `setting` and in each saved
  look's `background`, where one statement rebuilds the list in its order.
  The web app writes `view/<name>` and reads both spellings. It keeps
  reading `site:<name>` for as long as the pass keeps its statement,
  because a window that has not reloaded can write the old spelling
  between two server starts. The statement that compares
  `background_today` to a string is corrected.
- **Why the spelling has a slash.** A build already released reads
  `view/<name>` as a picture style it does not have. It keeps a look with
  that background in the list, saves it back unchanged, and draws the
  default picture for it (`parseSetting` in `lib/backgrounds/resolve.ts`
  and `canonicalBackground` in `lib/appearance/looks.ts`, the same in the
  stable releases `v0.2.1` and `v0.2.2`). It reads `view:<name>` as no setting at all,
  drops that look from the list, and erases it the next time a look is
  saved there. A skill's name is at most 64 lowercase letters, digits and
  hyphens (`check_name` in `skill_templates/skill.rs`), which one part of
  a style's path allows. `view` is reserved, and no picture style may be
  named it. This was read in the code and not run against a released
  build; the test before the release covers it.
- **Saved tabs.** No pass. The page corrects its own address.
- **The block in a page.** The page format becomes version 5. The node
  `site` becomes `skillView` with `formerly` holding `applet` and `site`,
  and the tag in page text becomes `<virtues-view ref="…">` with
  `<virtues-site>` kept as a `parseOnly` rule, so page text written with
  the old tag still reads. `skillView` is used because `view` already
  names every page node's component.

### What an older build shows, and what a rollback leaves

An app that has not reloaded since the server updated:

| Change | What that app shows | Lasts |
|---|---|---|
| The block | "Update the app to open it" on a page with a skill view, and on any page edited by an updated app | until it reloads |
| The background | the default picture where a skill's view was chosen | until it reloads |
| A saved look | the look stays in its list, and applying it draws the default picture | until it reloads |
| Pins | a pinned skill looks unpinned on its own page, and pinning it again there adds a second pin at `/site/<name>` | until it reloads; the second pin stays until you unpin it |
| The API | nothing, since `has_face` and `kind` are still sent | |

After `virtues rollback` to the release before this one: a page stamped
with the new version opens and refuses every edit until the server is
updated again, and a `view/<name>` background, in the setting or in a
saved look, draws the default picture. A pin stays at `/skill/<name>`.
That release opens it, and shows the skill as unpinned on its own page.
Nothing is deleted.

A newer build against an older server happens only when a server serves no
build the app can use. Pages with blocks are read-only there and their
skill views do not draw.

### The `face/` folder stays readable

The conversion to `SKILL.md` turns a `face/` holding only `index.html` into
`view.html` and leaves a face with more files as `face/`
(`skill_templates/convert.rs`). Nothing converts those, and it is not known
whether a real server has one. So slice 6 renames the code and keeps
reading the folder. Reconcile logs each skill that still has `face/`, and
the fallback goes in a later release once that line has been checked on
real servers.

## Slices

Slices 1 to 6 ship in one release. Each is its own commit and names what
proves it.

1. **A page put back under a new name is stamped.** Built 2026-12-14. In
   `doc_from_tree_state`, when the write-back changed anything, the page is
   stamped at the server's format version before it is saved. It closes the
   gap that version 4 shipped with. Proof, in `virtues-core/src/server/yjs.rs`:
   `a_tree_put_back_is_stamped_at_this_contract`, and over the socket
   `a_page_written_back_under_a_new_name_closes_the_client_at_its_old_stamp`.
   Both fail with the stamp switched off, where the older client is let in.
2. **The app's words and rules.** Built 2026-12-14, except that the
   first load of the Skills page with twelve views has not been measured.
   Every string in the table, the address
   word in `routes.ts` (with `sites.svelte.ts`, now `viewBuilds.svelte.ts`, and `SharedLinksView.svelte`,
   which pass the literal), the Skills page's order, and the helpers in
   `lib/skills/kind.ts`: one for "has a view", one for "is a server task",
   and the renamed rule for a skill that only shows something.
   `KIND_WORD` is replaced by `nounOf`, a function of the second, so no
   code indexes by a kind the server may still send. Proof: the `kind`,
   `order`, `routes`, `words` and `crumbs` tests, and the tests that assert
   strings (`toolPresentation.test.ts`, `document/access.test.ts`,
   `pageDocument.test.ts`).
3. **What the assistant is told.** Built 2026-12-14. The `skill` tool's description,
   `skills/new-skill/SKILL.md`, the capability sentences in
   `api/capabilities.rs` and `api/settings_draft.rs`, the notes
   `skill_templates/convert.rs` writes, and the `skill check` help. For
   agents in this repo: `skills/AGENTS.md`, `skills/AUTHORING.md`,
   [skill-shape.md](../build/skill-shape.md),
   [backgrounds.md](../build/backgrounds.md) and
   [design.md](../build/design.md). Add skill and view to
   [ontology.md](../build/ontology.md), which has no entry for either.
4. **The server's side.** Built 2026-12-14, with `API_VERSION` 28.
   `has_view` and the next `API_VERSION`, `/skill/{id}` in
   `api/attention.rs`, and the `FOLLOWERS` statements for pins, the
   background and saved looks. The web reads both background spellings, in
   the setting and inside a saved look, writes `view/<name>`, and matches
   pins by id. Setup's look step (`StepLook.svelte`) and the background's
   controls (`lib/backgrounds/controls.ts`) read the setting through
   `parseSetting`, so changing `parseSetting` covers them. Proof: the tests in `former_ids.rs` and `attention.rs`; a
   new one that a `/site/` pin, a `site:` background and a `site:` look are
   rewritten once, with the looks in their order, and left alone on a
   second pass; a test in `looks.test.ts` that a look whose background
   names a style the build does not have is kept, which is what an older
   build relies on; and a test that no picture style is named `view`.
5. **The block in a page.** Built 2026-12-14; the release test below has
   not been run. The contract's version 5, and every place the
   node's name is written by hand: `render.rs`, `diff.rs`,
   `publish_page.rs`, and the web's `markdown.ts`, `stats.ts`, `views.ts`,
   `commands.ts` and `skill.ts`.
   Missing `render.rs` would turn the block into a comment in a page's
   exported text, and missing `publish_page.rs` would leave the block in a
   published page. Proof: the corpus (`tests/corpus/cases.json`), the
   version tests in `lib.rs` and `skew.test.ts`, `ingest.rs`, and the
   release test below.
6. **One code name for the front end.** Built 2026-12-14. The server
   module is `server/skill_views.rs`, with `ViewFiles`, `view_for`,
   `view_in`, `view_csp` and the `view_*` handlers. The web has
   `SkillViewFrame.svelte`, `SkillPageSwitch.svelte`,
   `lib/skills/viewBuilds.svelte.ts`, `mintViewToken`, and `view` as the
   background's kind. Reconcile logs "this skill's view is still in a face/
   folder" for each skill that has one. The stored names stay: `has_face`
   and `kind` in the API, the `face_html` argument the setup tool still
   takes, and the former database role names. What was renamed, in Rust:
   `faces.rs` and its
   handlers and types, `face_csp` and the comment in
   `middleware/security.rs` that names it, `read_face` and `face_dir` in `api/publications.rs`,
   `is_face_path` and `face_origin_allowed` in `server/mod.rs` and
   `middleware/security.rs`, and the callers of
   `faces::ensure_skill_db_grants`. On the web: `FaceFrame.svelte`,
   `SiteSwitch.svelte`, `lib/skills/sites.svelte.ts`, `mintFaceToken`,
   `isPlainSite`, the background store's site names, and the `face` and
   `site` style classes. Nothing is named `SkillView` or a bare `View`,
   because `SkillsView` is the Skills page and every tab is a `*View`.
   Prose that names `faces.rs` is swept in the same commit, because
   `tools/check-manual.py` fails on a link that no longer resolves:
   [architecture.md](../build/architecture.md), the `Makefile`, the
   `postgres-dev` skill and
   [cycle-tracking-plan.md](cycle-tracking-plan.md).
7. **The manual.** The glossary drops Site and widens Skill, the
   backgrounds page and the two lines in the backup page are reworded, and
   the two planned pages in `docs/manifest.json` are renamed. It waits for
   the release, because the manual publishes from `main` and may claim only
   what ships.
8. **Other plans and records.** [site-writes-plan.md](site-writes-plan.md)
   is retitled and reworded: a view that saves your answers. The plans that
   say "site" for a skill's view are corrected:
   [semantic-resolution-plan.md](semantic-resolution-plan.md),
   [publishing-plan.md](publishing-plan.md),
   [context-panel-plan.md](context-panel-plan.md),
   [document-contract-plan.md](document-contract-plan.md),
   [wiki-maintainer-plan.md](wiki-maintainer-plan.md) and
   [appearance-lab-plan.md](appearance-lab-plan.md). One line in
   [inbox-list-plan.md](inbox-list-plan.md) says "sites" and may mean
   websites, so it is read before it is changed.

## The test before the release

It needs a server on the current release and one device that stays on the
older web build, which a Mac app whose window is never hidden does.

A release without the rule that lets the Mac and phone apps frame a view
(`view_csp` in `skill_views.rs`, added on 2026-12-14 and not in `v0.2.2`) leaves
a skill view's frame empty in those apps. The block is still in the page,
and an empty frame there does not fail a step.

1. On the current release make two pages: one with text, a skill view and
   more text, and one with only a skill view. Open both in the Mac app and
   on a phone. Put the phone in airplane mode and type a word in the first
   page. In Settings, Appearance, save a look whose background is one of
   your skills.
2. Update the server. Keep the Mac window visible.
3. In the Mac app, open both pages. Pass: "Update the app to open it."
   Fail: a page opens without its block.
4. From an updated browser tab, check that each page still has its block
   and that its exported text holds `<virtues-view`.
5. On a fresh copy each time: open the page in an updated tab and then the
   older app; the older app and then an updated tab; and type in the
   updated tab while the older app has the page open. The older app must be
   closed out of the page each time.
6. Take the phone out of airplane mode. Once it has the new build, the word
   typed offline and the block are both there.
7. In the older app, insert a skill view into another page. It must be
   refused, with nothing else changed.
8. In the older app, open Settings, Appearance. Pass: the look saved in
   step 1 is in the list. Save a second look there. In an updated tab both
   looks are listed, and applying the first draws the skill's view.
9. Restore the first page from its history. The block returns.
10. Run `virtues rollback`, open the first page, apply the first look, and
    write down what each shows.

## The case against, and what reduces it

The reviews were asked to argue against the plan. Their strongest points:

- **"Skill" means an ability.** A reading list is a thing you look at, and
  the glossary still defines a skill as written instructions. In other
  assistants a skill never has a screen. What reduces it: rule 4 above, so
  most strings say "your reading list" and not "your skill".
- **Charts lose their label.** The quantified self's main output is now
  one unlabeled kind among prompts. What reduces it: views first, and the
  live shot on the card.
- **A tracker's numbers lead the page.** With views first, someone in
  recovery sees their trackers' live numbers before anything else on the
  Skills page. Counts are allowed, and a tracker is something they asked
  for. Nothing nags or counts a lapse.
- **One noun covers what spends and what only shows.** The data sovereign
  cannot tell from the word whether a skill runs. What reduces it: a skill
  that only shows something has no switch, and its Options could say
  "Nothing runs" (an idea below).
- **"View" has the problem "site" had.** It already means a layout. What
  reduces it: rule 3, and the two tab errors reworded to "page". The owner
  kept the word knowing this.
- **Views first can sink a broken skill.** A skill with no view that needs
  you would sit below every view. Settled: the ones that need you stay
  first.
- **`view/<name>` is spelled like a picture style.** The spelling suits
  builds already released, and it reserves one style name for good. What
  it buys: no saved look is erased by an app that has not reloaded.
- **Renaming stored names buys nothing a person sees.** `/site/` has to
  open for good anyway, and the last rename of this block needed a second
  commit to stop it dropping blocks. What reduces it: slice 1, the test
  above, and reading both spellings everywhere.
- **One release shares one rollback.** The format version, the API and the
  rewrites go out together. What reduces it: the API only adds, and a
  rollback deletes nothing.
- **Server tasks would swamp the Virtues list.** Each connected account
  has a sync row. That is for the next plan, and it is why this one leaves
  `kind` alone.

## Ideas, not decided

- "Add a view" on a skill's page, which opens a chat with the request, and
  "Remove view" in its More menu.
- A third side, Latest, for a skill that has a view and also makes things,
  so what it last made is one tap from the view.
- "Latest" in place of "Skill" on the switch of a skill without a view,
  since every side of every page is now a skill's.
- The delete dialog lists where the view is used: pages, the background, a
  shared link, a pin.
- Options for a skill that only shows something says "Nothing runs".
- Typing `/` and the name of a skill that only shows something opens its
  view.
- A thin divider on the Skills page between the skills with a view and the
  rest, which would also give the order a visible cause on a phone.

## Server tasks follow in their own plan

The owner chose to fold server tasks in as well. That plan is
[server-tasks-plan.md](server-tasks-plan.md). It removes the word "task"
for what the server runs, moves the list of those skills out of Settings,
and stops the app reading `kind`. It ships in the same release as this
plan, built after these slices (owner, 2026-12-13: "Same release"). Where
it rewords a string this plan also rewords, its wording is the later one.

## What each persona gets

- **Narrative seeker:** nothing changes in what they do. A chart or a log
  their assistant made is still on the Skills page and still opens beside
  the chat. One fewer word to learn.
- **Quantified self:** the main audience, since they ask for most views.
  Their charts and trackers are listed first on the Skills page. A tracker
  keeps its address when it gets a view, and one they also start with `/`
  shows its `/name` on its card.
- **Tech prosumer:** "skill" is the word they know from other assistants,
  where it has no screen, so a skill with a view is something new to show.
  A shared link says the view's name.
- **Recovery:** the order of the Skills page changes, so their trackers
  come first. Nothing is counted against them, flagged or nagged.
- **Data sovereign:** nothing about where data goes changes. A view still
  reads through its skill's own read-only access, and a shared view is
  still listed on Shared links.

## What this plan leaves alone

- The Skills door, its name and its Yours and Virtues switch.
- Server tasks, apart from three sentences on their page that say "sites".
- Sources, which keep their own page.
- The Inbox's layout switch and the others named View.
- What a view can do. Saving answers from a view is
  [site-writes-plan.md](site-writes-plan.md).
