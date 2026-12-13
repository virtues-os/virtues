# A site becomes a skill with a view

**Status:** Proposed 2026-12-13, written against the code the same day.
Nothing is built. The owner asked for it on 2026-12-13 ("Write the plan")
and made all eight decisions the same day (below). Four of his answers
differ from what the plan first proposed: skills with a view are listed
first, the stored names are renamed, the change ships in one release, and
server tasks are to become skills too, in a plan of their own. One check is
open before a release: what the released Mac and iPhone apps do with a page
whose block has the new name.

The app has three words for one thing. A folder with a `SKILL.md` is a
skill, and the server calls it a site when it has a view and a server task
when it runs a program. This plan removes the first of those words. What
people called a site is a skill that has a view. Server tasks follow in a
second plan.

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

## What the code has today

### One row, and the kind is worked out

- `kind_of(has_view, runs_program)` in `virtues-core/src/scheduler/skills.rs`
  returns `site` when the folder has a view, `server_task` when it runs a
  program, and `skill` otherwise. A view wins: a folder with a view and a
  program is a site. Nothing stores the kind.
- Whether a folder has a view is a file: `view.html` beside `SKILL.md`, or
  the older `face/index.html` (`face_for` in
  `virtues-core/src/server/faces.rs`).
- The skills API sends both facts for each row: `kind` and `has_face`
  (`virtues-core/src/server/api/skills.rs`). The setup tool reports
  `has_view` (`virtues-core/src/tools/skill_setup.rs`).
- The web app already decides most things from `has_face`: whether a card
  shows a live shot (`SkillCard.svelte`), and whether a skill's page shows
  its view (`SkillDetailView.svelte`). It reads `kind === 'site'` in five
  places: `isPlainSite` in `lib/skills/kind.ts`, `skillsStore.sites` (which
  Recents and the background picker list), the line under a card in
  `SkillsView.svelte`, the delete dialog, and the address word in
  `lib/skills/routes.ts`.

### Where a person sees the word

| Where | What it says | Code |
|---|---|---|
| The switch at the top of a skill's page | Site, beside Options | `SiteSwitch.svelte`, `KIND_WORD` |
| Right-click on a card on the Skills page | Open site | `SkillsView.svelte` |
| The line under a card | "Refreshed 2 hours ago" or "Made 3 days ago" for one with a view, and its `/name` is not shown | `yoursLine` in `SkillsView.svelte` |
| A tab's label before the name loads | Site | `lib/tabs/registry.ts` |
| Recents: the filter and a row's tooltip | Site | `lib/sidebar/recents.svelte.ts` |
| Search: a result's noun, and the `#sites` filter | Site | `lib/search/results.ts` |
| The delete dialog | "site" in the question | `DeleteSkillModal.svelte` |
| The list of what a chat made | Site | `chat/about/inThisChat.ts` |
| The line a chat shows while the assistant works | "Setting up a site" | `chat/state/toolPresentation.ts`, `lib/skills/words.ts` |
| The page editor | "Site" in the insert menu, "Remove site", "Site height" | `lib/document/commands.ts`, `SkillNode.svelte` |
| The background picker | "Your sites", and "Your site" on the button | `BackgroundPicker.svelte`, `BackgroundControl.svelte` |
| Shared links | "A site, shared", and the page's two sentences | `SharedLinksView.svelte` |
| The share sheet | "1 site or file stays on your server." | `ShareSheet.svelte` |
| Settings, what the assistant can do | "Make sites and skills" | `CapabilitiesSettings.svelte`, `api/capabilities.rs`, `api/settings_draft.rs` |
| Settings, Server tasks | three sentences that name sites | `ServerTasksPage.svelte` |
| The address | `/site/<name>` | `lib/skills/routes.ts` |
| The manual | the glossary's Site entry, "Use one of your sites as the background", two planned pages named Sites | `docs/understand/glossary.md`, `docs/use/backgrounds.md`, `docs/manifest.json` |

The cards on the Skills page carry no Site or Skill label. A card with a
view shows a live shot of it, and one without shows a text tile.

### Where the model is told the word

- `skills/new-skill/SKILL.md`: "A skill with a view is a site. Call it a
  skill or a site when you talk to them."
- `skills/AGENTS.md` opens by saying "skill" is the code's word and never
  appears on screen. That stopped being true when the Skills door was built.
- `skills/AUTHORING.md` and `agents/build/skill-shape.md` each use the word
  four times.

### What is stored with the word

- A pin's address: `app_pins.url` can be `/site/<name>`
  (`skill_templates/former_ids.rs` writes that form for an old pin).
- A page's content: a view placed in a page is the document node `site`,
  written `<virtues-site ref="…">` (`crates/virtues-document/contract.json`).
  The assistant writes that tag when it puts a view in a page.
- The background setting: `site:<name>` in the profile's `ui_preferences`
  (`lib/appearance/looks.ts`, `lib/backgrounds/resolve.ts`).
- Open tabs, saved on each device in `localStorage`
  (`stores/window-shell.svelte.ts`).
- A view's own code can open an address with `virtues.open(route)`, so a
  `view.html` on someone's server can contain `/site/<name>`.

### The front end has three names in code

It is a view in the skill's folder (`view.html`), in the setup tool (`view`,
`has_view`) and in the route that serves it (`/view/:skill_id/`). It is a
face in the server module (`faces.rs`, `face_for`, `has_face`) and in the
web component (`FaceFrame.svelte`). It is a site in `kind` and in the
strings above.

### "Site" also means a website

Passwords, browsing history, bookmarks and the Mac browser's bar all use
"site" for a website you visit or sign in to (`PasswordsView.svelte`,
`BrowsingView.svelte`, `WebBar.svelte`, `virtues-core/src/api/passwords.rs`).
The app uses one word for two unrelated things.

## The shape

### One noun, and a part it can have

A skill is anything your assistant set up for you or that came with your
server. A skill can have a **view**: a page of its own that you open and
look at. Nothing is called a site.

A skill does not change what it is called when a view is added or removed.
Its address, its card and its page stay where they were.

### The Skills page

The page already draws every skill as one grid, so little changes:

- Skills with a view are listed first (owner, 2026-12-13: "Views first"),
  under Yours and under Virtues. Within the skills that have a view, and
  within the rest, the order is today's: the ones that are on, then the
  ones that are off. The sentence above the cards still names what needs
  you.
- The line under a card is chosen by what the skill does. One that runs on
  its own says when and how the last run went. One you start says its
  `/name`. One that only shows something says when it was made. A skill with
  a view and a `/name` shows the `/name`, which it does not today.
- Right-click says Open.
- A skill that came with your server and has a view is listed under Virtues.
  Today `cameWithServer` leaves it out because its kind is `site`. None
  ships, so nothing a person sees changes yet.
- `isPlainSite` keeps its rule under another name: a skill that only shows
  something has a view and no prompt, program or trigger, so it has no
  switch and no Off.

### A skill's own page

- Every skill opens at `/skill/<name>`. `/site/<name>` keeps opening,
  because a link written in a page's text and a view that opens one cannot
  be found and rewritten. The page already rewrites its own address after
  it loads.
- A skill with a view opens to the view. The switch at the top reads View
  and Options. A skill without one is unchanged.

### Chat

- The working line reads "Setting up a skill" whether or not it has a view.
- The assistant calls it a skill, says it has a view when that matters, and
  otherwise uses the thing's own name ("your water log").
- A view still opens beside the chat that made it.

### Recents and search

Recents keeps listing the skills you go back to, which are the ones with a
view. The filter and the noun say Skill. Search already takes `#skills` as
well as `#sites`, and `#sites` keeps working for anyone who types it.

### Pages

The insert menu's entry becomes "Skill view", and the block's own menu and
handle say "Remove view" and "View height". The stored block is renamed
too (below).

### Background

The picker's group lists the skills that have a view, as it does today,
under the heading "From your skills" (owner, 2026-12-13). The button on a
new chat says the skill's name, or "Your skill" before the name loads. The
stored value is renamed too (below).

### Sharing

Sharing a skill's view works as it does today. The Shared links page and the
share sheet say "view" where they said "site".

### What the server sends

- `kind` has two values: `server_task` for a skill that runs a program and
  has no view, and `skill` for everything else. A skill with a view and a
  program stays on the Skills page, as a site does today.
- `has_view` replaces `has_face`.
- The app and the server change in one release (owner, 2026-12-13: "One
  release").

### The stored names are renamed

The owner chose to rename what is stored as well (2026-12-13: "Rename them
too"). Each store has its own way:

- **The block in a page.** The document contract already renames a node:
  a node lists the names it was stored under in `formerly`, an element
  stored under one is read as the current node, and the server writes it
  back under the new name when it opens the page (`put_back_in_contract`
  in `crates/virtues-document`). Version 4 renamed `applet` to `site` this
  way. Version 5 renames `site` to `view`, with `formerly` holding both
  older names. In page text the tag becomes `<virtues-view ref="…">`, and
  `<virtues-site>` stays as a `parseOnly` rule so text written with it
  still reads. The names `view` and `virtues-view` are this plan's pick;
  no node has either today.
- **The background setting.** A migration rewrites `site:<name>` to
  `view:<name>` in `background` and `background_today` of
  `app_assistant_profile.ui_preferences`. The web app writes `view:` and
  reads both, with a dated note to drop `site:` once no released app
  writes it.
- **Pins.** A migration rewrites `app_pins.url` from `/site/<name>` to
  `/skill/<name>`, skipping a pin whose new address is already pinned, as
  `former_ids.rs` does for older addresses.
- **Saved tabs.** Each device rewrites its own when the app loads.

### What an older app shows after the release

The Mac and iPhone apps carry a web build of their own and can keep running
it after the server updates. Against a server on the new release, an app
still on an older build:

- shows an Off state on a skill that only shows something, and lists
  nothing under Recents' filter or "Your sites", because it reads
  `kind === 'site'`;
- draws the default background where a skill's view was chosen, because it
  does not read `view:<name>`;
- meets a page block stored under a name it does not know. What it does
  then has not been checked, and a block could be dropped when that app
  saves the page.

The first two put themselves right when the app updates. The third can
lose content, so it is tested before the release: open and edit a page
that has a renamed block in the released Mac and iPhone apps. If either
drops the block, the block's rename waits for a later release and the rest
ships.

## Slices

Slices 1 to 5 ship in one release. Each is its own commit.

1. **The app stops showing the word.** Every string in the table above, the
   address word in `routes.ts`, the order of the Skills page, and the five
   `kind === 'site'` reads moved onto whether the skill has a view.
   `KIND_WORD` loses `site`.
2. **The model stops being told the word.** `skills/new-skill/SKILL.md`,
   `skills/AGENTS.md`, `skills/AUTHORING.md`, the capability sentences in
   `api/capabilities.rs` and `api/settings_draft.rs`, the notes
   `skill_templates/convert.rs` writes, and
   [skill-shape.md](../build/skill-shape.md). Add the words to
   [ontology.md](../build/ontology.md), which has no entry for skill or
   view today.
3. **The server sends two kinds.** `kind_of` returns `skill` for one with a
   view, the API sends `has_view`, and the web type `SkillKind` loses
   `site`.
4. **The stored names.** Contract version 5 for the page block, the two
   migrations for the background setting and pins, and the saved tabs. Run
   the check of the released Mac and iPhone apps before this slice is
   released.
5. **One code name for the front end.** `faces.rs`, `face_for`, `Face`,
   `FaceFrame.svelte` and `has_face` become view, and the `face/` folder
   fallback goes with its dated note of 2026-10-27. `SiteSwitch.svelte`,
   `lib/skills/sites.svelte.ts` and the `doc-site` styles are renamed in the
   same change.
6. **The manual.** The glossary drops Site and widens Skill, the backgrounds
   page is reworded, and the two planned pages in `docs/manifest.json` are
   renamed. It waits for the release, because the manual publishes from
   `main` and may claim only what ships.
7. **Other plans.** [site-writes-plan.md](site-writes-plan.md) is retitled
   and reworded: a view that saves your answers. The plan for server tasks
   is written.

## Decided

The owner answered all eight on 2026-12-13. His answer is quoted as he
picked it.

1. **The word for the front end:** "View". A skill's page reads View beside
   Options, and the page editor's insert menu says Skill view.
2. **The Skills page:** "Views first". Skills with a view are listed before
   the rest. The plan had proposed no order by view.
3. **The background picker's heading:** "From your skills".
4. **The address:** "Yes, /skill/ for all". `/site/<name>` keeps opening.
5. **Server tasks:** "Fold them in too". They become skills as well, in a
   plan of their own (below). The plan had proposed leaving them.
6. **The stored names:** "Rename them too". The plan had proposed leaving
   them.
7. **Releases:** "One release". The plan had proposed two.
8. **The code's name for the front end:** "Yes, as the last step". It
   becomes view everywhere.

## Server tasks follow in their own plan

The owner chose to fold server tasks in as well. That plan is not written.
What it starts from:

- A server task is a skill that runs a program. It is listed in Settings on
  the Server tasks page (`ServerTasksPage.svelte`), opens at
  `/server-task/<name>`, and is called a Task there (`KIND_WORD`). In the
  rest of the app a task is one step in your Inbox
  ([ontology.md](../build/ontology.md)), so the word has two meanings today.
- Once server tasks are skills, `kind` has one value left and the field
  goes.
- The syncs behind your sources are server tasks, one row for each
  connected account.
- The owner's rule of 2026-12-10 stands: turning one off asks first, because
  "a lot of these are the core ELT pipeline". `mayTurnOff` already asks for
  any skill that came with the server.

What it has to settle: where the server's programs and the rows for each
account are listed on the Skills page, what happens to the Server tasks page
and its "Finished" and "For troubleshooting" folds, and what each row says
about what stops when it is turned off.

## What each persona gets

- **Narrative seeker:** nothing changes in what they do. A chart or a log
  their assistant made is still on the Skills page and still opens beside
  the chat. One fewer word to learn.
- **Quantified self:** the main audience, since they ask for most views.
  Their charts and trackers are listed first on the Skills page. A tracker
  keeps its address when it gains or loses a view, and one they also start
  with `/` shows its `/name` on its card.
- **Tech prosumer:** "skill" is the word they already know from other
  assistants. Sharing a view works as before.
- **Recovery:** nothing is counted or flagged. The change is words only.
- **Data sovereign:** nothing about where data goes changes. A view still
  reads through its skill's own read-only access, and a shared view is
  still listed on Shared links.

## What this plan leaves alone

- The Skills door, its name and its Yours and Virtues switch.
- Server tasks and the Server tasks page, until their own plan.
- Sources, which keep their own page.
- What a view can do. Saving answers from a view is
  [site-writes-plan.md](site-writes-plan.md).
