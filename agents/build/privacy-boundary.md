# Privacy boundary — where data leaves the box

**This page sets requirements.** It covers what a change that sends data off
the box must keep true, and what we may and may not claim about it. It is
written against `services/virtues-api/src/catalog.rs` (`enforce_zdr`) and the
prompt builders in `virtues-core/src/api/`. What the relay can and cannot see
is on the manual's [reach page](../../docs/operate/reach.md). A project is
`app_projects` in code.

## Summary

Storage and transport keep the owner's data on the box: the relay forwards
end-to-end-encrypted bytes it has no key for. **Inference is the exception, because
the assistant needs the data to answer.** Unless a slot points at a local model,
asking the assistant anything sends the relevant part of the owner's data to a
model provider.

## What leaves

| When | What goes out |
|---|---|
| A chat turn | the question, the retrieved records (message text, transcripts, calendar entries, transactions, anything `sql_query` returns), the narrative identity core and the standing rules |
| The nightly day write-up | the day's evidence — message and transcript text, transactions with merchant and amount, calendar entries with attendee names, app and browser titles |
| Day pages for the last week, once, in the setup pass near the end of Setup | what the nightly day write-up sends (the timeline cut, then the page), for each of the last 7 finished days, oldest first. A day that already has a page sends nothing, and a step that finds too little in a day to cut or write from makes no call. On the wallet the pass starts no new day once its own calls have cost $10; the hourly day write-up sends the days it left later, as it does for any missed day. The pass's findings are computed on the server with no model call (`virtues-core/src/api/setup_pass.rs`, `virtues-core/src/api/findings.rs`) |
| Project suggestions, once, in the setup pass near the end of Setup | one Standard-slot call over the last 30 days: the text of the owner's own messages in conversations where someone else also wrote, with the names of who each was with (a phone number or address is left out); calendar titles and place names from 30 days back to 30 ahead; the owner's own turns in AI chats imported from other sites; the recipients' names, subject and opening of mail the owner sent; the titles of pages they changed; the owner's name; and the names of their projects. The other side of a conversation and attendee lists are not sent. Capped near 45k tokens. It runs once, and a call that fails is tried up to twice more (`virtues-core/src/api/project_suggestions.rs`, `virtues-core/src/api/setup_pass.rs`) |
| Meet yourself, once, at the end of the setup pass | one Standard-slot call over what the pass made: the plain text of each written day page (up to 1,500 characters of each), the findings' sentences, each suggested project's name, brief and evidence lines, and a few lines of longer history: the names of up to six people who have written to you for years with the year each started, up to four calendar place names with when you went back (such as "since 2020"), and the year and caption of up to eight favorite photos (what you wrote on each, or the photo pass's description). Nothing else from the record goes with it. It makes no call when fewer than three days were written and no project was suggested, and none once the pass's calls have cost $10. A failed or unreadable reply is tried once more (`virtues-core/src/api/setup_meet.rs`) |
| The `meet-yourself` skill, once, after that call | one agent run on the Standard slot with `sql_query` and `semantic_search`. It starts with the written days' dates and titles, the findings' sentences, the suggested projects' names and briefs, and the first read's title, then sends whatever its queries and searches return, as any agent with those tools does. It runs only when at least five days were written and its own limit of $0.40 a run still fits under the pass's $10, which counts the run's calls. It stops after 3 minutes (`skills/meet-yourself/SKILL.md`, `virtues-core/src/api/setup_meet.rs`) |
| A task made without a time, while "Estimate how long tasks take" is on | one Lite-slot call with the task's title and notes, to estimate how long it takes |
| A message conversation, an email thread or an imported AI chat that has been quiet for an hour (a message conversation is one conversation-day of one chat with three or more turns and two people; a thread that only automated senders wrote to, such as no-reply, receipts and newsletters, makes no call), or a conversation the phone recorded once the day pass has cut its day (two or more voices; a recording with one voice makes no call) | one Lite-slot call with the conversation, and no tool: a message conversation's turns, both sides, each marked with the sender's name or "You", its date and times, and the title and summary of the previous conversation in the same chat; an email thread's emails, each without its quoted replies and signature, with the senders' names (an address in place of a name is sent as "Someone") and the subject; an AI chat's questions and answers; a recorded conversation's transcripts, recording by recording with their times, the voices numbered. With it go the name and the "what belongs in it" sentence of up to 30 of your projects that have Smart folder on and are not archived, so the answer can say which of them the conversation is about, and the names of the people, places and organizations named in it (up to 20, leaving out the people in it) and of up to 20 of your objects, each with the first line of the sentence you wrote about it, so the answer can say which of them it is about. Each is cut to its share of about 16,000 characters. Phone numbers and addresses are not sent. When the answer uses he, she or another gendered pronoun, the same text is sent once more with a request to use names. The answer, a title, a summary, a heading per exchange, an optional link to the previous conversation, the projects it names, the subjects it is about with a reason for each, and up to three tasks, is kept on the server; a subject's page lists the conversation with that reason, a task waits in the Inbox as a suggestion, and none is taken from an AI chat. A conversation that grows is sent again after its next hour of quiet, at most once every three hours. The server does this for conversations from the last two weeks, at most 25 of each kind every 15 minutes, $0.10 a run and $0.50 a day; `virtues summarize-conversations` reaches further back. A failed call is tried again a day later (`skills/semantic-resolution/SKILL.md`, `virtues-core/src/sessionize/summaries.rs`) |
| A project made in the app without a description, shortly after it is made, and the New project dialog when it asks for a draft | one Lite-slot call with the project's name, its goal and the name of its main link. Nothing from the record goes with it. It is made once for a project, and the draft is kept only if the description is still empty (`virtues-core/src/api/smart_folder.rs`) |
| Smart folder's setup on a project, each time the owner opens it or corrects it (the preview) | when the project has no description, the draft call above, which here also carries the kind and title of up to 12 records that a search on the server matched to the name. When the owner corrects it, one Lite-slot call with the name, the goal, the description, the titles of the records they said belong or do not belong, and their note. Then up to four Lite-slot calls that judge up to 48 records a search on the server matched, 12 to a call: the project's name, goal and description, and for each record its kind, its date, its title and up to 500 characters, which are a conversation's summary or the record's own words. Nothing is added to the project |
| Smart folder's look back, once after the owner starts it, and again only if they start it again or a run is lost | Lite-slot calls that judge up to 300 records a search on the server matched, from the time the owner chose to a year ahead (so a calendar event already planned is covered), 25 to a call, each sent as in the preview. The records are conversations, calendar events, transactions, saved links, documents and photo favorites. Looking back from today makes no call |
| A new calendar event, transaction, saved link, document or favorite photo, once search has indexed it, while at least one project has Smart folder on (the `semantic-resolution` skill, every 15 minutes) | one Lite-slot call for each 25 new records, with no tool: the name and description of each project that has Smart folder on (up to 30), and each record's kind, date, title and up to 500 characters of its own words. At most 100 records a run. A record dated more than 30 days ago is not sent, so a first sync of old history makes no call. With no Smart folder on, or nothing new, no call is made (`virtues-core/src/api/smart_folder.rs`) |
| The owner takes a record the server added out of a project, and three or more such removals have not been considered yet | one Lite-slot call with the project's name, goal and description, and the kind and title of up to 8 of the removed records. It asks whether they have something in common. If they do, the Inbox gets one suggestion with the description the model proposed, and nothing is written until the owner accepts it. Fewer than three removals, or a project with Smart folder off, makes no call (`virtues-core/src/api/smart_folder.rs`) |
| A day or time the app could not read, when the owner presses Return to have the server read it (the due date and reminder fields) | one Standard-slot call with the phrase the owner typed, today's date, the time and the owner's time zone. Nothing from the record goes with it. The app reads the common forms ("fri 9am", "7p tomorrow") itself, with no call |
| Photo favorites, after the owner turns them on in the iPhone app | one Omni-slot call per favorite photo, with **the picture itself** (at most 2048 pixels on its longest side; one frame of a video), the date and time it was taken, and the name of a place the owner has named. Coordinates are not sent. A changed picture is sent again. At most 100 a day (`virtues-core/src/photo_enrichment.rs`). The screen that turns photos on says a model provider describes each one |
| Transcription | **the audio itself**, not a transcript |
| A phone transcript that says "Virtues" or a reminder phrase ("remind me", "note to self", "don't let me forget", "make a note") | one Lite-slot agent run with `sql_query`, `create_task`, `add_note`, `answer_in_chat`, `suggest_task` and `tell_skill`, given the matching transcripts' text, when each recording started, its sounds, and the last 400 characters of the recording before it. It then sends what its queries return: the names and ids of active projects when the owner named one, and the titles of open tasks made in the last hour. A note for a project is written onto that project's Notes page on the server, and no page text is sent. A question asked by name starts one more run, on the Standard slot, with `sql_query` and `semantic_search`: it is given the question and sends whatever its queries and searches return, as any agent with those tools does. At most $0.15 a run and $1 a day (`skills/answer-resolution/SKILL.md`). A request for one of the owner's own skills shows that run the names and descriptions of those skills, and starts the one that fits with the owner's words as its message; that skill's run sends what it reads, on its own slot and limits. Transcripts with no match send nothing. At most $0.02 a run and $0.50 a day (`skills/spoken-requests/SKILL.md`) |
| Dictating into the chat composer in a browser tab (the mic button, in any browser that can record the microphone on a page loaded over HTTPS or from the same computer) | **the audio itself**, from the browser to the Vercel AI Gateway over a WebSocket, and from the gateway to the provider of the Dictation slot's model (`microsoft/mai-transcribe-2-streaming`, served by Azure, unless the slot changes). The audio does not pass through the box or `api.virtues.com`. The words come back to the browser on the same connection and go into the composer. Before each session the box asks `api.virtues.com` for a single-use token, sending only the model's id; `api.virtues.com` holds the gateway key, refuses a model the gateway does not list as zero retention on every route, and pins zero data retention into the token, which the browser cannot remove (measured 2026-12-03: a pinned token did not open a model that retains). That retention listing is each provider's own report to Vercel. Recording runs from the press of the mic until the next press, the send, or five minutes. The Mac app uses macOS dictation and the iPhone app uses Apple's recognizer on the phone; neither takes this route (`apps/web/src/lib/dictation/browser.ts`, `virtues-core/src/api/dictation.rs`, `services/virtues-api/src/routes/dictation.rs`) |
| Image generation | the prompt, and any image supplied to edit |
| A web search | the query the assistant wrote and, when it gives one, the objective behind it; the gateway's search vendor receives the query |
| A skill with an `agent` prompt | whatever that skill was written to read |
| An outside AI agent connected to `/api/mcp` (Claude Code, Claude Desktop or Cursor, through the Mac app's bridge or an agent key) | whatever its tool calls return: `sql_query` results from any table the SQL catalog lists (the `data_` and `wiki_` tables, pages, tasks, projects, and the titles and message text of chats with Virtues), `semantic_search` results and page text. It reaches that agent's lab under the owner's own account terms, without the zero-retention terms the chat's gateway enforces (`virtues-core/src/server/api/mcp.rs`, `MCP_TOOLS` in `virtues-core/src/tools/mod.rs`, `crates/virtues-registry/src/sql_catalog.rs`) |
| Settings: a drafted change (Return in the search field) | what the owner typed, and the current values of the settings it may change: names, work, employer, time zone, the assistant's name and style notes, the two spending limits |
| Settings: a sample reply ("How {name} talks to you") | the owner's display name, the assistant's name, and the style notes in the field, saved or not; the week it answers about is invented, so no record goes out |
| A Google account signed in through `api.virtues.com` (a credential with `api_connection_id`) | every Gmail and Calendar request and response for that account, in transit: box → `api.virtues.com` → Truto → Google. Neither `api.virtues.com` nor Truto stores a body, and `api.virtues.com` logs only the route pattern. Truto keeps the Google grant, and logs each call's method, status, path and query (which hold calendar ids, that is addresses, and message ids), caller address and timings. This is a temporary step until Virtues has its own verified Google app; an account connected the older way still goes from Google straight to the box (`services/virtues-api/src/routes/vendor.rs`, `virtues-core/src/api/vendor_api.rs`) |
| An Outlook account (every Outlook account is signed in through `api.virtues.com`) | every Outlook mail and calendar request and response for that account, in transit: box → `api.virtues.com` → Truto → Microsoft Graph. As in Google's row, no body is stored, `api.virtues.com` logs only the route pattern, and Truto keeps the Microsoft grant and logs each call's method, status, path and query (which hold calendar ids and sync tokens), caller address and timings. The sign-in asks Microsoft to read mail and calendars only. This is temporary, until Virtues has its own approved Microsoft app (`services/virtues-api/src/routes/vendor.rs`) |
| A bank is linked or removed through Plaid | Bank data itself goes box → `api.virtues.com` → Plaid in transit and is never stored. To cap linked banks per subscription, `api.virtues.com` keeps one row per linked bank in `linked_banks`: the account's opaque id and a SHA-256 of Plaid's item id. That tells us how many banks an account has linked, never which bank, and holds nothing Plaid's API accepts. The row is deleted when the bank is removed, and nothing records when or how it is used (`services/virtues-api/src/banks.rs`) |
| A watched Google calendar changes | Google calls `api.virtues.com` with no body: a random channel id and the box's random push id that the box chose, Google's opaque resource id, and a state word. `api.virtues.com` keeps the channel id until the box collects it. No event, address or account name passes through (`services/virtues-api/src/routes/push.rs`) |
| Home backgrounds: the list of styles, and a style when the owner picks it | box → `api.virtues.com` with the box's key: a request for the catalog of styles when an app loads the backgrounds and the box's copy is a day old (at most once an hour while it fails), which names nothing, and a request for a style's archive when the owner picks a style the box does not have, when the setting names a style the app ships only a starter part of (Watercolors) and the catalog first offers it whole, or when the catalog names a newer archive of one it has, which names that style. Both routes log nothing (`services/virtues-api/src/routes/backgrounds.rs`). `api.virtues.com` reads the files from object storage with its own key, so storage sees that server's address and the file name, never the box's. With `VIRTUES_BACKGROUNDS_SOURCE` set, the box asks that address instead and sends no key. The apps load the pictures from the box only (`virtues-core/src/api/backgrounds.rs`), or the starter's from their own copy |
| Any text job (chat, deep research, the day write-up, the setup pass, project suggestions, titles and summaries: every Lite, Standard or Deep call) while the owner is signed in to a ChatGPT plan | what that job sends on the hosted path, translated to the Responses API: box → `api.openai.com/v1/responses` with the owner's ChatGPT access token and `store: false`. virtues-api and the gateway are not in the path, so `enforce_zdr` does not apply. Image generation and audio never take this route (`virtues-core/src/api/chatgpt_plan/`) |
| Signing in with a ChatGPT plan, and keeping that sign-in | The app opens OpenAI's authorize URL in the owner's browser, carrying the box's `ext_agent_host_id` (a random `urn:uuid` made once, `box` secret `chatgpt_plan_host_id`), the name hint `Virtues` on a first registration, and the saved email as `login_hint` on a later one. The box then posts the code, the PKCE verifier and the issued client id to `auth.openai.com`, fetches OpenAI's signing keys, lists the plan's models at `api.openai.com/v1/models`, refreshes the token there before it expires, and on sign-out posts the refresh token to the revocation endpoint. Nothing from the record goes with any of these (`virtues-core/src/api/chatgpt_plan/oauth.rs`) |
| The owner says what brings them to Virtues (Setup's Welcome page, or Settings · Profile) | On a box linked to an account: box → the account service (`services/virtues-atlas`, `PUT /account/start-with`) with the box's key, carrying one of five words (`insights`, `days`, `threads`, `numbers`, `ownership`) or `null` when the owner clears it. Atlas keeps it on the account row and nothing reads it back through the API. It is sent again when the box links to an account (`virtues_api::start_with`). Nothing the owner wrote and nothing from their data goes with it, and a box with no account key sends nothing. It is not part of any prompt, so no model provider receives it. |
| The Mac app checks for a newer version of itself: 5 seconds after it opens, paired or not, then every 6 hours, and when the owner presses Check now on This Mac | Mac → GitHub, not the box: a plain GET of `github.com/virtues-os/virtues/releases/download/mac-latest/latest.json`, which GitHub redirects to its release file host. It carries the user agent `tauri-plugin-updater/<version>` and, like any request, the Mac's IP address; the URL names no person, server or app version. When the manifest lists a newer version, the app downloads the signed bundle from the same release (about 41 MB) and checks its signature before staging it. Nothing from the record goes with either. A copy running from a disk image, from macOS's translocated copy, or that this user can't replace sends neither (`check_for_update` in `apps/web/src-tauri/src/main.rs`, `apps/web/src-tauri/src/bundle_location.rs`) |

Hosted path: box → `api.virtues.com` → the AI gateway → the model's provider.
Two parties besides the provider handle the request in the clear. The provider
per slot is whatever `crates/virtues-registry/src/models.rs` names; never hard-
code a provider list in copy.

ChatGPT plan path: box → OpenAI, for text only, while the owner is signed in.
No party of ours handles the request.

## What must stay true

- **Zero data retention is attached per request, by the model.**
  `enforce_zdr` asks the gateway to route only through zero-retention
  endpoints for every model except one the gateway marks `zdr: "none"`. It is
  not a user setting: a global switch would silently downgrade every background
  job for as long as it stayed flipped.
- **A retained model is an explicit per-slot choice.** The picker labels it
  *Retained* (`ModelCatalog.svelte`); choosing it affects only that slot.
- **An unknown model id enforces.** A typo or a model newer than the hourly
  catalog fails with an error instead of reaching an endpoint whose retention we
  cannot verify.
- **Embeddings run on the box, and search doesn't rerank.** Search never sends
  data out to be indexed.
- **The usage ledger records metadata only** — model, tokens, cost. No prompt
  or completion log exists on our side.
- **BYO AI moves the boundary to the owner's vendor.** Calls go to their
  endpoint under their terms; ZDR enforcement is ours only on the hosted path.
  Web search is the exception: their endpoint cannot run it, so with a key
  set it still takes the hosted path, as the settings page says.
  Never claim BYO is more private (see [`byo-ai-plan.md`](../plan/byo-ai-plan.md)).
- **A ChatGPT plan moves text to OpenAI under the owner's own account.** It
  takes the Lite, Standard and Deep slots and nothing else; image generation
  and audio keep going to the BYO key or the subscription, and web search to
  the subscription. A refused call (the plan's usage limit, a sign-in that
  ended) is never re-sent through the wallet. The tokens are a sealed
  `credentials` row; signing out revokes the session at OpenAI and empties
  the row.
- **Every kind of record can reach a model.** The assistant reads the whole
  record, cycle and symptoms included, through the SQL tool, search, the day
  write-up, suggestions, the chat's circumstances and entity articles. There
  are no per-kind switches.
- **Export writes on the box.** `virtues export` writes plain files to a
  folder on the server; nothing is uploaded.
- **A local model keeps only its own slot's calls on the box.** A slot pointed at a local
  endpoint keeps that slot's inference on the box; titles, summaries and
  transcription still go wherever their own slots point.

## What we must not claim

- **"Private by construction" for inference.** The relay cannot read traffic —
  cryptography enforces that. Zero retention is enforced on our side and
  contractual on the provider's side: it is a real guarantee we can check, but it
  still depends on the provider keeping its promise.
- **"Coordinates never leave."** The day write-up reduces GPS to distance and
  pace on the box, but chat's `sql_query` can read `data_location_point`, so a
  question about where you were sends coordinates, unless the owner has
  turned off Places you've been.
- **Zero data retention, or any retention period, for the ChatGPT plan
  path.** OpenAI's Sign in with ChatGPT docs require `store: false` and say
  nothing about how long plan-usage requests are kept. `store: false` only
  means the response is not saved for later retrieval through the API. What
  we may say: the requests go to OpenAI under the owner's ChatGPT account,
  outside the zero data retention the subscription asks for, and they count
  against the plan's usage limits.
- **"Blind relay" or "no records"** as unqualified properties. The relay sees
  which device keys talk, from which addresses, and how much passes when;
  "keeps no records" is an operational description, not an attested property.

A new path that sends record content off the box — a new skill capability, a
new cloud feature — adds a row to "What leaves" in the same change.
