# Sources redesign

**Status:** drawn on 2026-11-20 and liked by the owner ("This looks
fantastic!"). He then said "lets build". Slices 1 to 7 are built and merged
to `staging`, with no recorded run on a real server. Decisions 2, 3, 4, 5, 7
and 8 are still open and can change what was built.

The design is four boards on one Claude Design canvas, private to the owner:
<https://claude.ai/artifact/3fKB4LyFaS4qXwdT3ApAsK>. The boards are the
Sources page, one account source (Google), one device (iPhone) and the
connect window.

## What each persona gets

Checked against [personas](../build/personas.md), primaries first.

- **Narrative seeker.** Each source says in a sentence what it brings, and a
  source's state is a sentence ("Strava needs you to sign in again").
- **Quantified self.** Health, places, money and runs lead the list. Each
  stream says how far back it goes and has a small line of arrivals.
- **Tech prosumer.** A short list, one connect window, and switches for what
  the assistant may do.
- **Recovery.** No counts, no "0 connected", no progress bars, no alarms. One
  sentence when something needs you.
- **Data sovereign.** Each source page lists what your server reads and what
  your assistant may change. Streams and SQL stay one click away.

No page marks anything as on or off your server. Where data goes stays in the
manual and [privacy-boundary.md](../build/privacy-boundary.md). How each
provider signs in did not change.

## What was built

1. **The catalog.** `skills/sources.toml` and `FEATURED` in
   `virtues-core/src/tools/connection_registry.rs` (Todoist and Linear).
   Plaid shows as "Banks" and Chat History as "Past chats". Grok's sync is
   removed, and a server that connected it lists the connection as no longer
   installed so it can be disconnected. The MCP Registry search is replaced
   by one link, "Add it by its address".
2. **One Sources page** (`SourcesPage.svelte`): a sentence at the top only
   when a source needs you, then Connected, Add a source, and "Tools your
   assistant can use". The section strip is gone, and its old route words
   forward (`SourcesView.svelte`). Query and the full list of streams moved
   to Settings › Data. No search until the list passes about 20 entries.
3. **One page per source** (`SourceDetail.svelte`, at `/sources/<id>`): a
   status sentence, what your server reads (one row per stream with a line of
   the last twelve weeks), what your assistant can do, recent runs, accounts,
   and Disconnect. `/sources/cred_…` forwards to its source.
4. **Assistant switches per source.** `virtues-core/src/api/capabilities.rs`
   has `email` and `calendar`; the Google page shows both, with the words in
   `apps/web/src/lib/sources/capabilities.ts`. A source's switches show only
   while one of its accounts is connected.
5. **Device pages** (decision 6). `/sources/ios` and `/sources/mac` give each
   paired device a section and Unpair. The iPhone page shows the muted places
   and says the schedule is set on the phone. Settings keeps This device.
6. **The connect window** (`ConnectWindow.svelte`, steps in
   `connectFlow.svelte.ts`): what your server will read and what your
   assistant may do, then the provider's page, then done, or an error with
   Try again. Nothing leaves the app until Continue. Past chats opens there
   too.
7. **The manual.** `docs/setup/sources.md`, listed in `docs/manifest.json`.

## Not built

- **Disconnect's "delete what it has".** It needs a deletion scoped to one
  source through `api::deletions` and the owner proof. Today Disconnect says
  the data stays.
- **A per-kind permission list for the iPhone**, which the server does not
  have, and the Wallet row.
- **Folding `DevicePairModal` and `ApiKeyConnectModal` into the one window.**
  Onboarding opens them as well, and all of them use the same `Modal`.
- **Tools copy.** The line under tools must never say nothing is copied: a
  tool's result is kept in the chat's history on your server.

## Decisions

Decided:

1. **The cut list** (2026-11-21). The owner: "yes rm szpier, airtable, canva,
   monday, stripe, atlassian, no idea how those got in there, rm mcp registry
   but keep that one link. but add back gh stars and instagram saves!" GitHub
   stars and Instagram saves are back. Grok stays cut, since the owner did
   not ask for it.
6. **Device pages** (2026-11-20). The owner: "In Sources".

Open, each needs the owner's words:

2. **Data of a cut source** on servers that connected it (Grok chats): keep
   the rows, or offer to delete them through `api::deletions`.
3. **Notion:** the sync source, the MCP tool, or one row that sets up both.
   They sign in separately, and only the source is listed today.
4. **Brand marks:** in each brand's color (as drawn) or all in ink.
5. **Query and the full streams list:** Settings › Data, as built, or
   somewhere else.
7. **Audio schedule on the web:** read-only for now, or build the schedule on
   the server first so a Change link works.
8. **Wallet row:** shown only once FinanceKit ships on the phone.

Delete this plan once the decisions are settled, and leave a record if the
reasoning is worth keeping.
