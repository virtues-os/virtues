# Sessions: records grouped into the conversations they belong to

**Status:** All nine slices (0 to 8) and the audits' fixes are built and
merged to `staging`, and `staging.N` prereleases carry them. No stable release
does (checked 2026-12-01). On 2026-11-30 the cuts, the Lite titles, the pages
and the assistant's search were checked on a copy of a real server's data,
and the project owner read the titles and summaries: "They read right". The
whole history has not been indexed on a real server. No decision is open.
When a stable release carries it, this plan splits as "When this ships" says.

## Why records need a session

Records arrive one message, one email, one recording or one page visit at a
time, and people read and search in larger units. The project owner,
2026-11-29: "It is also a UI concern, user navigating, understanding the
themes, contexts, and story arcs of their data."

## The words this plan uses

- **Session** is the code word for any rollup of records into a span.
- **Conversation** is the word people see for a session where people talk: a
  message conversation, an email thread, a chat imported from another
  assistant. An email thread is never called a thread in the app, because a
  thread is a container you make.
- **Exchange** is a stretch of back and forth inside a message conversation,
  or one question and its answers in an AI chat.
- **Browsing** is the word people see for a run of page visits.

## The project owner's decisions

1. **A table per kind** (2026-11-29): "I'd lean towards a table per kind".
   One exchanges table for every kind, a core job with no shared crate, the
   `data_` prefix.
2. **Titles and summaries on Lite** (2026-11-29): "yes, good idea, summary and
   title on lite."
3. **Message boundaries matter** (2026-11-29): "not sure, but this is
   important."
4. **Threads link the rollup** (2026-11-29): "yes, not the raw data records, but
   the aggregate moreso."
5. **The word** (2026-11-29): "Yes, conversation."
6. **The conversation page** (2026-11-29): turns read as a transcript; the path
   sits under the person; no splitting or joining boundaries in the first
   version; the summary is shown.
7. **Audio** (2026-11-30): boundaries, "Measure first"; the day article, "Use
   audio conversations".
8. **Email and AI chats** (2026-11-30): revived threads, "Measure first"; AI
   chat search, "Pairs as exchanges"; scope, "your recommendation" (titles,
   summaries and the page).
9. **The Lite call files conversations into threads** (2026-11-30): "Automatic
   threads only", then "and also suggest though". Migration 0136 and
   [thread-agent-plan.md](thread-agent-plan.md) cite this as decision 8, its
   earlier number.
10. **Threads, slice 7** (2026-11-30): magnets, "Leave to that plan"; story
    arcs, "Simple rule now".
11. **Browsing** (2026-11-30): the word "Browsing"; "No model"; "30 min, then
    measure".
12. **The audit** (2026-11-30): "Yes, fix them", then "Yes, rewrite it" (this
    document).
13. **The exchange gap and revived email threads** (2026-11-30), after gap
    histograms were read on a copy of his own server: "Yes, settle both". The
    gap is an hour, and an email thread stays one conversation however long it
    goes quiet.
14. **Speaker continuity and travel** (2026-11-30). Passing each audio chunk
    the speakers of the one before: "leave as is for now, we'll have to
    diarize and identify with a better pipeline in the future". Nights on
    travel days stay at 4am in the day's zone: "whatever your rec is,
    timezones with our days and apps and data is mightily finnicky"; the
    recommendation was to change nothing.
15. **Cutting audio by loudness and the number of speakers is rejected**
    (2026-11-30): "I think this is just the wrong thing to 'look for'
    holistically for conversation changes: Let's ideate a better boundary
    system."
16. **The audio rule** (2026-11-30), shown beside the old cut on his own
    recordings: "Go". Calendar events end nothing, and a model never draws a
    boundary.
17. **Browsing rules** (2026-11-30): "whatever your rec is", which was the
    rule under "Where sessions are cut", pages listed by site as well as in
    order, no model, and no counts on the page.
18. **Real data** (2026-11-30): "feel free to use more of my servers data to
    read/test, just DO NOT rm it/overwrite". Tests run on a copy; the
    original is opened read-only.
19. **What counts as a conversation** (2026-11-30): "Yes, build that". Two or
    more people spoke in it, read from the speakers in the messages, because
    the server cannot always tie a conversation to a person.

## Tables and columns

| Records | Table | Migration |
|---|---|---|
| Messages (iMessage, SMS, Slack and Discord imports) | `data_message_session` | 0124, 0140 |
| Email threads | `data_email_session` | 0132 |
| Chats imported from other assistants | `data_ai_chat_session` | 0132 |
| Phone audio: conversations and the quiet between them | `data_audio_session` | 0130 |
| Web browsing | `data_browsing_session` | 0137 |
| Exchanges | `data_session_exchange` | 0124, 0132 |
| `continues` links, and ids a re-cut retired | `wiki_session_links`, `wiki_session_redirects` | 0126, 0127 |

Membership is a rule and nothing is written onto raw rows: a conversation is
its `conversation_id` (and, for messages, its span), an exchange is its parent
and its span, a browsing run is the visits in its span. `member_count` is for
the model and never shown on a page. `data_browsing_session` and the `wiki_`
tables are left out of `sql_catalog.rs`, which is near its byte budget. The
code is `virtues-core/src/sessionize/`, run every 15 minutes by
`sessionize::spawn`.

## How a session keeps its id

Threads, links and search hits name a session by id, so the id survives every
re-cut (`sessionize/carry.rs`).

- **Minted once**, never derived from times or from the first member, because
  a backfill or an import adds older members.
- **Carried by overlap.** A new session keeps the id of the old one it shares
  the most members with. In a split, the half with more members keeps it.
- **Redirects.** An id no session kept points at the session with most of its
  members. The page, the refs resolver and search labels follow it. Exchange
  ids are carried the same way and have no redirects.
- **After a re-cut** (`carry::settle`), a session that lost members leaves
  search at once, and what a model wrote from its words goes: link reasons, a
  filed item's reason, and open `file` and story-arc suggestions. Lost members
  means fewer of the old ones, or any line of the old `content` missing.
- **One writer at a time.** A re-cut and a title write take one advisory lock
  (`carry::lock`). The server has few database connections, so a page never
  waits long: opening one sets `opened_at` only when the lock is free, and a
  rename waits five seconds and then asks you to try again.

## Where sessions are cut

A closed session is re-cut only when a member is deleted, a backfill lands in
its span, or the rules change.

- **Messages.** One chat on one day. The day splits at a recorded sleep of
  three hours or more, or at 4am in the day's zone. Exchanges split at an
  hour's gap (`VIRTUES_EXCHANGE_GAP_MINUTES`, or fitted from 30 or more
  `virtues label-gaps` labels). It closes once its source has delivered a
  message from after the night boundary, or 48 hours after it.
- **Two people speaking** (`messages::is_conversation`). Every message belongs
  to a session, so "Part of" and deletion work the same everywhere. A session
  with one speaker, such as a code from a short number, gets no title, is not
  on a person's page and is not indexed as a conversation.
- **Email and AI chats** (`threads.rs`). The thread or the imported chat,
  closed a day after its last member. A thread only automated senders wrote
  to is `is_automated`.
- **Audio.** A conversation ends when speech stops for 15 minutes, or when you
  arrive somewhere new while speech has paused for five, so talking as you
  walk in stays one conversation. Days cut by the earlier loudness rule are
  cut again in the background and keep their ids.
- **Browsing.** A run ends where no page came for 30 minutes
  (`VIRTUES_BROWSING_GAP_MINUTES`), or an app that is not a browser kept focus
  for 15. A longer gap makes one run span most of a day, and five minutes
  away cut a sitting at every short detour.

## Titles, summaries and links

`sessionize/summaries.rs` asks the Lite slot once per closed, untitled
conversation from the last two weeks, 25 per kind each pass.
`virtues summarize-conversations` reaches further back. Browsing, audio and
automated email get no call, and a message conversation needs three turns.
[privacy-boundary.md](../build/privacy-boundary.md) lists what the call sends.

- **It writes** a title, a summary of one to three sentences to "you", a
  heading per exchange, a `continues` link to the previous conversation, and
  the threads the conversation is about. The summary describes what was said
  and does not judge, score, diagnose or guess at feelings.
- **Writes are guarded.** A title is written only if the conversation was not
  re-cut since the model saw it. Your own title (`is_title_yours`) is never
  written over, and clearing it asks for a new one at once. A session that
  grew is titled again only while you have not opened it.

**Story arcs** (`sessionize/arcs.rs`). Three or more conversations linked by
`continues`, none of them in a thread, become one thread suggestion, at most
one a day. Accepting it files them into the new thread.

## The conversation page

`/conversation/<id>` (`ConversationView.svelte`, `api/conversations.rs`) shows
the person or group, a title you rename in place, the summary with a fold
saying a model wrote it, and the turns as a transcript under a heading per
exchange, with no counts. `?at=<message id>` and `?exchange=<id>` scroll to
their target. A record's page says "Part of", and a person's page lists their
conversations. `/browsing/<id>` (`BrowsingView.svelte`, `api/browsing.rs`)
lists a run's pages In order or By site.

## Search

Closed sessions are indexed. A message's own search text carries who the chat
was with and no date, so changing the home zone re-embeds only sessions. The
assistant's `semantic_search` keeps at most two hits per conversation and
gives each message hit its conversation: the link, summary, exchange heading
and up to four turns either side. It never returns browsing, because no model
reads browsing. Your own search finds it.

## Threads

A thread item links a conversation, one exchange or a browsing run. You file
by hand from the page's menu, and the Lite call names the active threads a
conversation is about (decision 9). A thread set to Adding: Automatic gets the
item (`added_by = 'model'`), shown as "Filed: <reason>" with a Remove.
Removing it stores a set-aside suggestion (`suggestions::set_aside_filing`),
so the model never files that page there again. Any other active thread gets a
`file` suggestion through the gate in
[thread-agent-plan.md](thread-agent-plan.md). Magnets stay with that plan.

## Deleting

Every removal of a member goes through `api::deletions`, which re-cuts the
sessions it touched at once and writes text only from the members left. A
re-cut that fails takes its sessions out of search until the next pass
(`carry::cut_again_later`). Sessions cannot be deleted directly. What a
provider saw before a deletion is governed by that call's retention terms
(`enforce_zdr` in privacy-boundary.md).

## What leaves the server and what each persona gets

Only the Lite call's input leaves. Cutting, ids, labels, story arcs and
browsing stay on the server, and the manual says so in "Conversations and
browsing" (`docs/setup/sources.md`).

- **Narrative seeker:** a conversation read whole, with a title, a summary and
  headed exchanges, and answers that quote the exchange.
- **Quantified self:** the default is unchanged, and sessions are a unit to
  measure later, such as time in conversation with each person.
- **Tech prosumer:** rename in place, arriving at the exact message, and
  filing that is undone in one tap.
- **Recovery:** what was said, in order, with no counts, scores or streaks.
  Story arcs are only suggestions.
- **Data sovereign:** browsing never leaves the server, and the manual says
  what the summaries send.

## What is built

| Slice | What it built | Where |
|---|---|---|
| 0 | `session-check`, `label-gaps`, `search-eval` | `cli/session_check.rs`, `cli/search_eval.rs` |
| 1 | Message conversations, exchanges, ids, the deletion re-cut | `sessionize/messages.rs` |
| 2 | Lite titles, summaries, headings, `continues` links | `sessionize/summaries.rs` |
| 3 | The conversation page, redirects, "Part of" | `api/conversations.rs` |
| 4 | Search: sessions indexed, hits with their conversation | `tools/semantic_search.rs` |
| 5 | Audio on the shared shape, the day article by audio session | `sessionize/audio.rs`, `carry.rs` |
| 6 | Email and AI chat conversations | `sessionize/threads.rs` |
| 7 | Filing into threads, story arcs | `sessionize/arcs.rs`, `api/suggestions.rs` |
| 8 | Browsing | `sessionize/browsing.rs`, `api/browsing.rs` |
| Later | `is_conversation`; the speech-pause audio rule, which removed `changepoint.rs` and `virtues audio-check`; three audits' fixes; indexes for the passes (0138) | the same files |

## What is still owed

**Measurements on a real server:** the browsing gap histogram in
`virtues session-check`, on a server that has browsing, and a
`questions.jsonl` for `virtues search-eval`, scored before and after.

**Not built:**
- Meeting-tool calls (Fathom, Fireflies.ai, Granola) as audio conversations:
  `audio::sessionize_day` leaves them out.
- Audio titles, summaries and a page (with Where from the overlapping visit,
  and playback from an exchange), and headings inside a long conversation.
- On the conversation page: Ask about this conversation, Delete these
  messages, the outline as a sheet on a phone, marking the shared words on
  arrival, and opening from the day page and from search results.
- One view across kinds ("every conversation with David this week").
- Redirects for exchange ids. A thread item for an exchange keeps the old id
  after a merge.
- Search text split at exchange boundaries, and email and AI chat hits
  carrying their conversation as message hits do.
- `continues` links for email and AI chats.
- Magnet offers, with the thread agent plan's magnets.

**Seen while indexing, outside this plan's code:**
- A search is slow while the indexer is embedding, because both use the one
  embedding process.
- The indexer's "last 30 days first" has no upper bound, so every future
  calendar event is embedded ahead of mail and messages.
- Long emails are slow to embed.

**A leftover:** `Chunk.end` in `api/day_article.rs` is written and never read.

## Open decisions

None. `cli/session_check.rs` cites the revived-email-thread question as open
decision 2; decision 13 settled it. Two things wait on work elsewhere: telling
speakers apart in audio (decision 14), which is what would split a
conversation that runs for hours, and a real trip to judge nights on travel
days.

## Mistakes to avoid

- Rebuilding a session without evicting its search rows and the model text
  about it keeps deleted words findable.
- Closing a message conversation on the clock alone freezes it before an
  offline collector delivers the rest.
- A day cut with `::date` uses the database's time zone. Use the day's zone.
- iMessage timestamps are whole seconds, and reactions are message rows.
- A query that runs every 15 minutes must be indexed or bounded.
- Labels and measurements made on a server stay on that server.

## When this ships

- **The release note** says the message search text changed, so every message
  is embedded again by the normal 15-minute drain, the last 30 days first,
  with search answering from the old vectors meanwhile. On 10,000 invented
  messages an Apple M5 Pro's CPU embedded about 66 records a second. At the
  code's estimate of 50 a second, 100,000 messages take about half an hour of
  drain time and a million about five and a half hours.
- **This plan is deleted.** The contract (cutting, ids, carrying, closing,
  deletion) moves to `agents/build/sessions.md`, the measurements and the
  audits to a record in `agents/record/`, and what is still owed to a short
  plan. About twenty files cite this one, eight of them migrations, which keep
  their citation and get a pointer in the new home.
