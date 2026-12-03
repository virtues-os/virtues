# Settings: a landing page, then a page per section

Status: slices 1 to 8 are built, and what remains is under "Left to do".
Decided with the owner on 2026-11-17 on the "Settings navigation" design
canvas. The pages have changed since, so
`apps/web/src/lib/settings/index.ts` is the current list of pages and
settings. This plan keeps what was decided, where each slice lives, and what
is left. Checked against the code on 2026-12-01.

## The shape

Web paths are under `apps/web/src/lib`, server paths under
`virtues-core/src`.

- **Settings opens on a landing page** (`components/settings/SettingsLanding
  .svelte`): the search field, a site map with a link to every page
  (`LANDING`: Assistant, Account, Server, and This device where the device
  has a page), and Changed lately.
- **Each section is a page** (`SettingsSection.svelte`) with the same top
  (`SettingsPage.svelte`): a link back, the title, one sentence.
- **A setting gets a page of its own** when it is a list that grows, a
  chart, a table, or more than about three controls. Its row opens the page
  in the same tab, so Back returns.
- **A row** is the label and one line of help on the left and the control on
  the right. Nothing carries a count, a badge or a dot.
- **One list.** `SETTINGS` in `settings/index.ts` is what the pages, the
  search field and ⌘K all read. A setting is added, renamed or moved there
  once.

## Search

- Each keystroke lists the matching settings from every page, in place of
  the rest of the landing page, grouped by page. `matchSettings` ranks by
  the title and the words people use for a setting. It does not correct
  typos. Esc clears the field.
- ↑ and ↓ pick a result. Return opens its page at the row, which lights
  once.
- Return with no row picked asks the settings agent (`POST
  /api/settings/draft`, `api/settings_draft.rs`, `DraftCard.svelte`). One
  Lite-slot call reads the 22 settings it may change (`FIELDS`: profile
  fields, units, keep recordings, the assistant's name and style, six
  capability switches, six appearance settings) and answers with changes,
  options to pick from, a page to open, or an answer to a question about
  your settings. Nothing is saved until you apply it. An applied change is
  listed in Changed lately as the assistant's, with Undo.
- The agent sends you to a page (`PAGES`) when you have to be there: a key
  goes from you to your server without passing through the model, a card
  payment is yours to start, and a device has to be in your hand.

## The assistant's name

The name stays a setting, and its default is "Virtues"
(`DEFAULT_ASSISTANT_NAME`). It titles the assistant's own page, and copy uses
it where the assistant is the actor in a sentence, with "your assistant"
where no name was chosen. It never labels a button that starts something
("New chat" stays), and there is no greeting or avatar.

## Slices

1. **The list of settings.** Built: `settings/index.ts`. Rows are drawn by
   each page's own components.
2. **The landing page and a page per section.** Built. `SectionNav.svelte`
   is deleted.
3. **Filter and the bar.** Replaced by the landing page's search.
4. **Changed lately.** Built: migration 0081, `api/settings_changes.rs`,
   `GET /api/settings/changes` and `POST …/:id/undo`. It lists the last four
   weeks, up to 500 rows (`LATELY_DAYS`, `LATELY_LIMIT`). Undo refuses a
   change that a later one replaced.
5. **Return asks the assistant.** Built; see Search.
6. **Sources, SQL and Terminal.** Built. Sources is one page at `/sources`,
   opened from the Server line and ⌘K. Streams and Query are pages under
   Your data (`/virtues/data/streams`, `/virtues/data/query`). Terminal is
   the ⌘K command "Open a terminal on your server". The planned button in
   the window's corner is not found in the code; Settings opens from the
   sidebar. The server's own skills are at Server tasks
   (`/virtues/server-tasks`).
7. **New settings.** Built: heading font, body font and text size; reduce
   motion (`stores/motion.svelte.ts`); what the assistant can do
   (`api/capabilities.rs`: the chat leaves an off tool out and the tool
   runner refuses it); the style preview (`api/style_preview.rs`); Backup as
   a page (`/virtues/backup`, with commands and no buttons, because each
   step runs on the server); units; keep recordings (`api/recordings.rs`:
   the sweeper deletes audio older than 30, 90 or 365 days once it is
   transcribed, and transcripts stay); export everything (`virtues export`,
   `cli/export.rs`).
8. **⌘K.** Built: a Settings group, the `#settings` scope, and Return opens
   a setting's page at its row. ⌘ , opens Settings.

## Built and then removed

- **What the assistant may read** (one switch per kind of record) was built
  on 2026-11-17 and removed on 2026-11-18 (f6111e7a8): the assistant reads
  every kind of record. The same change retired "What the assistant
  remembers".
- **Suggested questions** and their switches were removed on 2026-11-20.
- **Needs you** is not on the landing page. It is on the new-chat page and
  in the Mac app.

## Left to do

- "Revoke" still labels the button in the share sheet
  (`components/skills/ShareSheet.svelte`). The plan removes that word, and
  a device page says "Unpair".
- The ethnicity field is gone from the page, and `api/profile.rs` still
  takes it.
- The two spending limits the plan moved to Billing are not found in the
  code, on Billing or on Models and spending.
- The phone, which the plan left for later with the same landing page and
  section pages.

## Open questions

- Whether "Subjects it never raises" moves to its own page once it has more
  than a few rules.
- Whether Changed lately shows changes made from another device. The plan
  records no owner answer for the four-week reach it was built with.

## Who it serves

- Narrative seeker: a landing page with one search field, short pages in
  sentences, changes asked for in plain words, and a preview of how the
  assistant will sound.
- Quantified self: what AI has cost and how the server is doing are one link
  away, with charts.
- Tech prosumer: results as you type, drafted changes, settings in ⌘K.
- Recovery: no counts, badges or warnings; Changed lately is a plain list.
- Data sovereign: what the assistant can do, export, keys, shared links and
  every device are a link away from the landing page.
