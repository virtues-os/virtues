# More sources

**Status:** proposed 2026-11-21. Slices 1 to 5 (Outlook, meeting notes,
photos, imports, Slack) are built and merged to `staging`; none has run
against a real account, phone or download. Outlook is hidden in the catalog
until Truto's side is installed. Zoom is left to the meeting tools (decision
2) and Google Contacts to the iPhone (decision 6). No decision is open.

The owner, on 2026-11-21: "lets do favorites on photos from iphone since ALL
photos might be way too much right? but all photo metadata? thoughts? then
yes granola/fathom/fireflies/zoom if theyre easy. spotify yes. outlook mail
and calendar, we can use truto for now. google contacts, yes. slack and
discord, yes. amazon orders, yes."

Every source lands on the Sources page from
[sources-redesign-plan.md](sources-redesign-plan.md). The rule from
2026-11-20 still applies: build our own integration first, and use Truto only
where the vendor's own approval is the obstacle.

**Personas** ([personas](../build/personas.md)): meeting notes, photos and
messages give the narrative seeker more of what happened, and listening and
orders give the quantified self numbers for a chart. Nothing here shows a
count on a page, and photos never read the Hidden album. Outlook passes
through Truto, which [privacy-boundary.md](../build/privacy-boundary.md)
records and the manual must say when Outlook is offered.

## Slices

1. **Outlook Mail and Calendar, through Truto.** Built:
   `services/virtues-api/src/routes/vendor.rs` (a read-only allow-list),
   `virtues-core/src/api/vendor_api.rs`, and the `outlook-mail-sync` and
   `outlook-calendar-sync` skills, which write the existing email and
   calendar records with `source_provider = 'outlook'`.
   - **Hidden** (`hidden = true` in `skills/sources.toml`, `NOT_IN_SETUP` in
     `StepMore.svelte`), because Truto's Production environment does not have
     its `outlook` integration installed.
   - **To offer it:** install that integration, deploy virtues-api, sign in a
     real Outlook.com and a real Microsoft 365 account, then remove the two
     flags and add Outlook to `docs/setup/sources.md`.
   - **Untested:** whether Truto forwards the `Prefer` header, what Truto
     records as the account's address, and whether a work tenant lets a
     person consent.
   - **Trap:** Outlook connections have their own table (virtues-api
     migration 0018). In `google_connections`, a rollback to the image from
     before Outlook would delete them when it listed Google.
2. **Meeting notes: Fathom, Fireflies.ai, Granola.** Built: three `api_key`
   sources with polling syncs (`fathom-meetings-sync`,
   `fireflies-meetings-sync`, `granola-meetings-sync`) and one shared row
   writer, `skills/src/meeting.rs`. Fathom's key also returns meetings shared
   with the person's team, so Fathom asks for their email. Granola gives an
   API key only on its business plans.
   - **Terms to read before shipping** (each vendor's terms, 2026-11-21).
     Fathom's general terms forbid "any automated tool" and do not except its
     own API. Fireflies.ai's ask for written consent before building software
     that interacts with the service. Granola's forbid storing "any
     significant portion" of content and building a competing product. None
     forbids a person sending their own data to a model.
3. **Photo favorites from the iPhone.** Built 2026-11-25: migrations 0099 and
   0111, the `photos` stream in `ios_ingest`, `apps/web/plugins/photos`,
   `virtues-core/src/photo_enrichment.rs`, `/api/photos` and the wall at
   `/photos`. Only favorites leave the phone. iOS offers no favorites-only
   permission, so it asks for the whole library.
   - **Open:** what describing a picture costs (not measured), the whole
     library, day pages showing a favorite, and one photo arriving twice from
     an iPhone and an iPad on one iCloud library, whose local identifiers
     differ.
4. **Imports: Spotify, Amazon orders, Discord.** Built: migration 0100 adds
   `data_activity_listening` and `data_financial_purchase`, with no lane and
   no day source, so nothing shows a count. `POST
   /api/imports/:source/upload` (`virtues-core/src/server/api/imports.rs`)
   stages the file and starts `spotify-import`, `amazon-orders-import` or
   `discord-import`; `ImportCard.svelte` serves these and Past chats.
   - **Why imports.** Spotify's live API serves 50 recent plays. Reading a
     personal Discord account through the API breaks Discord's terms, and
     its package has only your side.
   - **Not kept:** Spotify's IP address and country per play; Amazon's
     addresses, payment details, gift messages and tracking numbers.
   - **Spotify recent plays (decision 5).** Each person makes a Spotify app
     and pastes its Client ID. The box signs in with PKCE
     (`crates/virtues-helpers/src/auth/own_app.rs`), virtues-api's
     `/byo/spotify/callback` only bounces the browser to the box, and
     `spotify-recent-sync` writes the plays.
5. **Slack, as an import of a workspace export** (decision 1). Built: the
   `slack-import` skill through the imports route. It keeps only
   conversations the owner is in, and no file links, which expire.
6. **Zoom.** Not built (decision 2).
7. **The manual.** `docs/setup/sources.md` has a line for each source but
   Outlook. Delete this plan when Outlook is offered or dropped.

## Left after the 2026-11-21 audit

- **Not run anywhere real:** photos from a phone, the three meeting tools,
  Outlook, a real Spotify app, and a real download of each import.
- **Return addresses.** virtues-api accepts a return address only on a
  private network, `localhost`, `.local`, or a public hostname in its
  `OAUTH_RETURN_HOSTS`. A box reached at its own domain or a tailnet name
  cannot sign in to Outlook or Spotify until its name is listed, and Outlook
  then says to link the server, which is the wrong reason.
- **Spotify's redirect address** is written into `OwnAppConnect.svelte`, so
  a box on another OAuth proxy shows the wrong one. Signing in again asks
  for the Client ID although the box has it.
- **Spotify's two clocks.** A recent play and a download play merge only when
  `played_at` and the download's stop time agree to the second, which Spotify
  does not document.
- **Imports** check a staged file by its folder's name only.
- **Imported sources stay under "Add a source"**, because the Sources list
  sorts by sign-ins and an import has none.

## Decisions

1. **Slack: import a workspace export.** The owner first chose "Apply to
   Slack's directory" on 2026-11-21. Slack's guidelines list apps that
   "export or backup message data" as unsuitable, its API terms forbid bulk
   export, and an app outside the directory reads 15 messages a minute. The
   owner then chose "Import an export". Only a workspace's admins can make
   one.
2. **Zoom: left to the meeting tools.** The owner, on 2026-11-21, chose
   "Leave to meeting tools (Recommended)". Our app would need Marketplace
   review, the API terms forbid copying data read through the API, and the
   API reaches only meetings the person hosted. The three meeting tools
   record Zoom calls, including ones the person only attended.
3. **Meeting transcripts live in the transcript record.** The owner, on
   2026-11-21, chose "Transcript record (Recommended)" over a new meeting
   record and the past-chats record. A meeting is one row in
   `data_communication_transcription` with `source_table = 'meeting'`.
   Recorded minutes, audio sittings and session titles leave meeting rows
   out so nothing counts twice.
4. **Photos: favorites only.** On 2026-11-21 the owner answered the slice
   with "Yes, slice 3". On 2026-11-25 they narrowed it: "I think too that we
   start with favorites right now for photos and call it photo favorites, and
   then get to the entire corpus of photo library later on once we have more
   understanding of how to work with this." Then: "Yes, build it".
5. **Spotify recent plays: built, with each person's own Spotify app.** The
   owner first chose "Add recent plays". Spotify's Developer Policy
   (2025-05-15) says not to ingest user data read through the API into an AI
   model, not to analyze it, and not to store it indefinitely. With that in
   front of them the owner said "build it anyway. we're not trainign etc".
6. **Google Contacts: left to the iPhone.** The owner, on 2026-11-21: "Leave
   to iPhone". The iPhone already sends the phone's contacts, Google's
   included when the phone syncs them. One more scope on the Google
   connection does not work: Truto's custom call is tied to
   `www.googleapis.com`, and Google serves the People API only at
   `people.googleapis.com`.
