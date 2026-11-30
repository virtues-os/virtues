# Sessions: records grouped into the conversations they belong to

**Status:** All nine slices are built on `wave` (2026-11-29 to 2026-11-30). The
eight defects an end-to-end audit found are fixed (`9ab6dbbb9`), and so are
seven of its eight smaller ones. On 2026-11-30 every cut was run on a copy of
a real server's data: none failed, a second pass changed no id, and sampled
conversation and browsing pages, a person's list, "Part of" and a deletion
all returned. Twenty real conversations were titled through a local gateway
with no failure, and the project owner read the titles and summaries: "They
read right". The conversation, email, browsing and person pages were opened
in a browser against a server on that copy, which found two things to fix (a
picture the server cannot send, and a page listed many times in a row). The
last month of messages and conversations on the copy was indexed with the
shipped embedding model, and the assistant's search was scored on it: nearly
every sampled message and titled conversation came back first for its own
words, no result list held more than two hits from one conversation, every
message hit carried its conversation, and no browsing came back. The whole
history has not been indexed, and nothing has shipped. This plan now describes what is built, what
is still owed, and the decisions waiting on measurements from a real server.
When it ships it splits as "When this ships" says.

## Why records need a session

Records arrive at the source's grain: one message, one email, one five-minute
recording, one page visit. People think in larger units: "my messages with David
Okafor on Tuesday evening", "the conversation about the lease", "the hour I
spent looking at flights". Two things need that unit.

- **Reading and navigating.** The project owner, 2026-11-29: "It is also a UI
  concern, user navigating, understanding the themes, contexts, and story arcs
  of their data."
- **Search and the assistant.** A match on one message hands the model one line
  of an exchange; a match with its conversation hands it the exchange.

## The words this plan uses

- **You** is the person whose server it is. **The project owner** makes product
  decisions for Virtues; their decisions are quoted.
- **The Lite slot** is the cheapest model slot in the slot registry
  (`crates/virtues-registry/src/models.rs`). Which model fills it is a setting
  on each server, and no model id appears in code.
- **Session** is the code word for any rollup of records into a span.
- **Conversation** is the word people see for a session where people talk: a
  message conversation, an email thread, a chat imported from another
  assistant. The project owner, 2026-11-29: "Yes, conversation." An email
  thread is never called a thread in the app, because a thread is a container
  you make.
- **Exchange** is a stretch of back and forth inside a message conversation, or
  one question and its answers in an AI chat. It is what you would quote, and
  what a thread can link.
- **Browsing** is the word people see for a run of page visits (the project
  owner, 2026-11-30). It is a session and not a conversation.

## The project owner's decisions

Quoted from the project owner, by date.

1. **A table per kind** (2026-11-29, settled before slice 1): "I'd lean towards
   a table per kind", then the schema picks: a table per kind, one exchanges
   table for every kind, a core job with no shared crate, the `data_` prefix.
2. **Titles and summaries on Lite** (2026-11-29): "yes, good idea, summary and
   title on lite."
3. **Message boundaries matter** (2026-11-29): "not sure, but this is
   important."
4. **Threads link the rollup** (2026-11-29): "yes, not the raw data records, but
   the aggregate moreso."
5. **The word is conversation** (2026-11-29): "Yes, conversation."
6. **The conversation page** (2026-11-29): turns read as a transcript; the path
   sits under the person; no splitting or joining boundaries in the first
   version; the summary is shown.
7. **Audio boundaries** (2026-11-30): "Measure first". The day article reads
   audio conversations: "Use audio conversations".
8. **Email and AI chats** (2026-11-30): revived threads, "Measure first"; AI chat
   search, "Pairs as exchanges"; scope, "your recommendation" (titles and
   summaries, and the page).
9. **The Lite call files conversations into threads** (2026-11-30): "Automatic
   threads only", then "and also suggest though".
10. **Threads, slice 7** (2026-11-30): magnets, "Leave to that plan"; story
    arcs, "Simple rule now".
11. **Browsing** (2026-11-30): the word "Browsing"; "No model"; "30 min, then
    measure".
12. **The audit** (2026-11-30): "Yes, fix them" (the eight defects), then "Yes,
    rewrite it" (this document).
13. **The exchange gap and revived email threads** (2026-11-30), after gap
    histograms read from a copy of the project owner's own server: "Yes,
    settle both". The exchange gap is an hour, and an email thread stays one
    conversation however long it goes quiet.
14. **Speaker continuity and travel** (2026-11-30). Passing each audio chunk
    the speakers of the one before: "leave as is for now, we'll have to
    diarize and identify with a better pipeline in the future". Nights on
    travel days stay at 4am in the day's time zone: "whatever your rec is,
    timezones with our days and apps and data is mightily finnicky", and the
    recommendation was to change nothing.
15. **Audio boundaries are to be redesigned** (2026-11-30). On cutting by
    loudness and the number of speakers: "I think this is just the wrong thing
    to 'look for' holistically for conversation changes: Let's ideate a better
    boundary system."
16. **The audio rule** (2026-11-30), after the old cut and the proposed rule
    were shown side by side on the project owner's own recordings: "Go". A
    conversation ends when speech stops for 15 minutes, or at an arrival
    somewhere new when speech has also paused for five minutes; calendar
    events end nothing; a run with one voice throughout is not called a
    conversation; a model never draws a boundary.
17. **Browsing** (2026-11-30): "whatever your rec is". The recommendation,
    made after reading real browsing: keep the 30-minute gap, since a longer
    one makes a run span most of a day; list a run's pages by site as well as
    in order, since most changes of site inside a run go back to a site
    already open in it; and let another app hold focus for 15 minutes, not
    five, before it ends a run, since five cut a sitting at every short
    detour. No model, and no counts on the page.
18. **Real data** (2026-11-30): "feel free to use more of my servers data to
    read/test, just DO NOT rm it/overwrite". Tests run on a copy; the
    original is opened read-only.
19. **What counts as a conversation** (2026-11-30): "Yes, build that". A
    message session is called a conversation only when two or more people
    spoke in it. The project owner asked whether the server can always tie a
    conversation to a person; it cannot, so the rule reads the speakers in
    the messages and never the person link.

## Which records get a session

| Records | Session | Status |
|---|---|---|
| Messages (iMessage, SMS, Slack and Discord imports) | Message conversation, cut at each night, with exchanges | Built |
| Email | Email conversation, one per thread | Built |
| Chats imported from other assistants | AI chat conversation, with question-and-answer exchanges | Built |
| Phone audio | Conversations (runs of speech ended by a pause) and the quiet stretches between them; the ones with speech are searchable | Built, no titles and no page |
| Meeting-tool transcripts (Fathom, Fireflies.ai, Granola) | One audio conversation per call | Owed: `sessionize_day` leaves them out |
| Web browsing | Browsing run | Built |
| App sessions, photos, listening | App stints, photo bursts, listening sets | Outside this plan |
| Spans (calendar events, sleep, workouts, visits, symptoms, cycle logs) | None; these are what sessions overlap | |
| Standalone items, links between rows, numbers without words | None | |

## Tables and columns

A table per kind fits the registry, the record routes and the SQL catalog,
which all assume one table per ontology.

| Table | Migration | Kind columns |
|---|---|---|
| `data_message_session` | 0124, 0140 | `conversation_id`, `is_group_message`, `is_conversation` |
| `data_email_session` | 0132 | `conversation_id`, `subject`, `is_automated` |
| `data_ai_chat_session` | 0132 | `conversation_id` |
| `data_audio_session` | 0130 (reshaped) | `speaker_mode`, `avg_db` |
| `data_browsing_session` | 0137 | `domains` (the top sites) |
| `data_session_exchange` | 0124, 0132 | `session_ontology` (`message_session` or `ai_chat_session`), `session_id`, `ordinal`, `heading` |
| `wiki_session_links` | 0126 | `from_*`, `to_*`, `kind` (`continues`), `reason`, `made_by` |
| `wiki_session_redirects` | 0127 | `from_ontology`, `from_id`, `to_id` |

The conversation tables share these columns, by the names in
`.claude/rules/columns.md`: `id`, `started_at`, `ended_at`, `member_count`,
`participant_ids`, `content`, `title`, `summary`, `summary_model`,
`summarized_at`, `summary_tried_at`, `is_open`, `closed_by`, `is_title_yours`,
`opened_at`, `source_table`, `source_provider`, `created_at`, `updated_at`.
`data_browsing_session` has no people and no summary columns, because no model
reads it. `member_count` is for the model and never shown on a page.

Membership is a rule: a message conversation is its `conversation_id` and its
span; an exchange is its parent and its span; an email or AI chat conversation
is its `conversation_id`; a browsing run is the visits in its span. Nothing is
written onto raw rows.

Links and redirects take the `wiki_` prefix: they are derived from records, as
`wiki_refs` is, so they need no ontology descriptor. Neither is in the SQL
catalog. `data_browsing_session` and the links table are left out of
`sql_catalog.rs`, which is near its byte budget.

Every sessionizer lives in `virtues-core/src/sessionize/`: `messages.rs`,
`threads.rs` (email and AI chats), `audio.rs`, `browsing.rs`, with the shared
`carry.rs` (ids), `summaries.rs` (the Lite call), `arcs.rs` (story arcs) and
`labels.rs` (gap labels). `sessionize::spawn` runs them every 15 minutes.

## How a session keeps its id

A thread, a link and a search hit name a session by id, so the id survives
every re-cut (`sessionize/carry.rs`).

- **Minted once.** An id is created when a session first appears and is never
  derived from times or from the first member. A backfill, an export or an
  import adds older members and would change either.
- **Carried by overlap.** A re-cut pairs each new session with the old one it
  shares the most members with, and that session keeps the id. When a session
  splits, the half with more members keeps it.
- **Redirects.** An id no new session kept points at the session holding most
  of its members (`wiki_session_redirects`); redirects that pointed at it move
  along, and with no members left they go. The page, the refs resolver and
  search labels follow redirects.
- **What follows a re-cut** (`carry::settle`): a session that lost members, or
  is gone, leaves search at once, and the indexer embeds a changed one again;
  links of a gone session go and links of one that lost members lose their
  reason; thread items move with a merged id and go with a gone one; a
  model-filed item's reason and any open `file` or story-arc suggestion naming
  the session go with the words they were written from.
- **Lost words.** A session counts as having lost members when it holds fewer
  of the old session's members, or when any line of its old `content` is
  missing from its new text (`carry::lost_words`), so a deletion and a
  backfill in one re-cut, or an edited message, still drop what a model wrote.
  For conversations the speaker's name is left out of the comparison, since a
  sender's name is often filled in after the message arrives. Audio sessions,
  whose text is one line of chunk summaries, and runs of browsing at the
  300-line cap are judged by count alone.
- **One writer at a time.** A re-cut reads the old rows and writes the new ones
  inside one transaction holding an advisory lock on what it rewrites
  (`carry::lock`): the conversation, all audio sessions, or all of browsing.
  Writing a title and its failure stamp take the same lock. A page never waits
  long for it, since the server has few database connections: opening a page
  sets `opened_at` only when the lock is free, and a rename waits five seconds
  and then asks you to try again.
- Exchange ids are carried the same way inside their parent, with no redirects.

## When a session is open and closed

A session is open while new members can join it. A closed one is re-cut only
when a member is deleted, a backfill lands in its span, or the rules change.

| Kind | Closes |
|---|---|
| Message conversation | At the night boundary after its last message, once its source has delivered a message from after that boundary, or 48 hours after the boundary if the source stays quiet (`messages.rs`) |
| Email and AI chat | A day after its last member (`threads.rs`) |
| Browsing run | When the next page comes after the browsing gap, or the gap has passed |
| Audio session | Cut from a finished day, so always closed |

A message, email or AI chat conversation that a background pass fails to cut
is handed to the next pass, for up to four passes in a row (an hour). The list
is kept in memory; after a restart, or once it has used its tries, the
conversation is cut again when its messages next change.

## Where sessions are cut

**Messages** (`messages.rs`). A conversation is a conversation-day: it splits at
a recorded sleep start of three hours or more between two messages, or at 4am in
the day's time zone on a night with no sleep recorded. Inside a day it splits
into exchanges at the exchange gap, an hour (decision 13). A server can set
its own with `VIRTUES_EXCHANGE_GAP_MINUTES`, or by fitting 30 or more gap
labels (`virtues label-gaps`). Reactions are
members and never start an exchange. Group chats split the same way.

**A conversation needs two people speaking** (`messages::is_conversation`,
decision 19). Every message belongs to a session, so "Part of", deletion and
membership work the same everywhere. A session is a conversation when its
turns, reactions left out, have two or more speakers: you are one, and each
other sender is one by handle. A code from a short number, an alert, or a text
you did not answer that day is one voice: it gets no title, is not on a
person's page, and is not indexed as a conversation, though its messages are
found as messages and its page still opens. A group chat you only read is a
conversation. A conversation with no linked person keeps its title and shows
the sender's number or handle.

The rule rests on hypotheses about message timing, which `virtues session-check`
tests on any server: replies peak at seconds; between a minute and several hours
the counts fall off with no valley; the clear break is overnight.

**Email and AI chats** (`threads.rs`). The thread or the imported chat is the
conversation. Each email's quoted replies and signature are split off its own
words (`split_quoted`). A thread only automated senders wrote to is
`is_automated` (`virtues_helpers::handles::is_automated_address`). A thread
stays one conversation however long it goes quiet (decision 13): on the
project owner's server, threads revived after days were rare.
An AI chat's exchanges are each question and the answers to it.

**Audio** (`audio.rs`, decision 16). A day's recordings are cut into
conversations and the quiet stretches between them. A conversation is a run of
speech: it ends when speech stops for 15 minutes, or when you arrive somewhere
new while speech has paused for five minutes, so talking as you walk in stays
one conversation. A quiet stretch ends when speech starts or the recording
stops. Calendar events, loudness and changes of subject end nothing.
`speaker_mode` is the most voices heard at once; one voice throughout is
"Solo audio", not a conversation. Each session's `closed_by` says why it
ended. Days cut by the earlier loudness rule are cut again in the background,
ten a pass, and keep their ids. Conversations that run for hours in one place
stay whole until speakers can be told apart; headings inside them are owed.

**Browsing** (`browsing.rs`). A run ends where no page came for the browsing gap
(30 minutes, `VIRTUES_BROWSING_GAP_MINUTES`) or another app held focus for 15
minutes between two pages, browsers excepted (decision 17).

## Titles, summaries and links

`sessionize/summaries.rs` asks the Lite slot once per closed, untitled
conversation that ended in the last two weeks, at most 25 per kind each pass,
oldest of them first. `virtues summarize-conversations` reaches further back.

- **Who gets a call.** A message conversation (two people speaking) with three
  or more turns; an email
  thread with one email that is not automated; an AI chat with a question and
  an answer. Browsing and audio get none.
- **What the call is shown.** The turns (each exchange held to its share of
  about 16,000 characters), the date and times, the names in it (an address or
  a phone number goes as "Them" or "Someone"), for a message conversation the
  previous titled conversation in the same chat, and the name and
  `instructions` of up to 30 active threads.
- **What it writes.** A title, a summary of one to three sentences under 50
  words written to "you", a heading per exchange, a `continues` link to the
  previous conversation with its reason, and the threads the conversation is
  about (see "Threads"). The summary describes what was said; it does not judge,
  score, diagnose or guess at feelings. An answer that uses a gendered pronoun
  is asked for once more.
- **Writes are guarded.** A title is written only if the conversation has not
  been re-cut since the model was shown it (its `updated_at` is unchanged);
  your own title (`is_title_yours`) is never written over. A session that grew is titled again only while you have
  not opened it.
- **Failures wait a day** (`summary_tried_at`), and that stamp survives a
  re-cut unless the conversation's words changed.
- **Clearing your title** asks the Lite slot for one again at once, in the
  background, however old the conversation is (`summaries::title_again`). A
  conversation whose call failed is due again after its day whatever its age.

**Without a model.** Boundaries, ids, exchanges, labels, links made by rules and
search need none. A conversation with no title shows a fixed label: "Tuesday
evening" for a message conversation or an AI chat (a start before 4am belongs to
the night before, where the night splits), its subject for an email thread, "Browsing, Tuesday evening"
for a run.

**Story arcs** (`sessionize/arcs.rs`). A chain of three or more conversations
linked by `continues`, none of them in a thread, becomes a thread suggestion
(`app_thread_suggestions.source = 'arc'`), at most one a day, named after the
newest. Accepting files the conversations into the new thread.

## The conversation page

`/conversation/<id>` (`ConversationView.svelte`, `api/conversations.rs`) opens
message, email and AI chat conversations. `/record/<ontology>/<id>` still shows
the raw row.

1. **Path:** the person it was with, or the group by name, then the title,
   renamed in place from the page bar or the tab.
2. **Properties:** With (people), When in words, Subject (email), How (iMessage,
   Gmail, "Imported from Claude"), In (the threads holding it). No counts.
3. **Summary,** with a fold saying a model wrote it.
4. **The conversation:** a heading per exchange with its time; turns as a
   transcript, the speaker's name only when it changes, your words a step
   lighter in ink; pictures from the attachments route; a tapback as a line
   under its message; an email thread one section per email with the rest of
   each email folded; an AI chat question by question.
5. **Outline** in the margin; hidden on a narrow page.
6. **Arrival:** `?at=<message id>` scrolls to a message and marks it;
   `?exchange=<id>` scrolls to an exchange.
7. **After it:** Continues links, Earlier and Later in the same chat (and the
   arrow keys), a line to the day page.
8. **Menu:** Copy link, Show the record, Add to thread.

A message's, email's or AI chat turn's record card and record page say "Part
of" (`/api/conversations/of/:id`), and a person's page lists their message
conversations and email threads.

**The browsing page,** `/browsing/<id>` (`BrowsingView.svelte`,
`api/browsing.rs`): the label or your title, When, Sites, In, each page with its
time and site (opening the site), Earlier and Later, and the same menu. The
pages list In order or By site, where each site is a heading with the times
you were on it and its pages under it; nothing is counted. A page opened
again right after itself is listed once.

## Search

- **Sessions are searchable once closed:** a header (the kind, the people or
  sites, the day in the home zone), the title and summary when written, then
  `content`, in the indexer's usual word windows. Message, email, AI chat, audio
  sessions with speech, and browsing runs are all indexed.
- **A message's own search text** carries a header naming how it was sent and
  who the chat was with: "iMessage with David Okafor", then "You: Sure". It has
  no date, so changing the home zone re-embeds only sessions. That change
  re-embeds every message once (see "When this ships").
- **The assistant's `semantic_search`** asks for twice the results, keeps at most
  two per conversation, and gives each message hit its conversation: the link,
  label, summary, exchange heading and up to four turns either side of the hit,
  held to 1,200 characters. Session hits link to their page. Browsing runs are
  left out of this tool, because no model reads browsing; your own search on the
  server finds them.

## Threads

Thread items link a conversation (`/conversation/<id>`), one exchange of it
(`/conversation/<id>?exchange=<id>`) or a browsing run (`/browsing/<id>`). You
file by hand from the page's menu.

The Lite call names the active threads a conversation is about, each with a
reason and optionally the exchange:

- **A thread set to Adding: Automatic** gets the item (`added_by = 'model'`,
  with the reason). Its list shows "Filed: <reason>" with a Remove. Removing
  it stores the filing as a set-aside `file` suggestion for the whole page
  (`suggestions::set_aside_filing`, marked `taken_out`), which follows the
  session through a merge. The model never files any part of a page into a
  thread where a suggestion to file it was already made or set aside, and
  removing and filing take turns under one lock per thread.
- **Any other active thread** gets a `file` suggestion through the gate in
  [thread-agent-plan.md](thread-agent-plan.md).

Magnets stay with the thread agent plan, whose magnet section says the model's
filing stands beside them.

## Deleting

Every removal of a member goes through `api::deletions`, which re-cuts the
sessions it touched at once: message conversations, email and AI chat
conversations, audio sessions and browsing runs. The re-cut writes text only
from the members left, and "How a session keeps its id" lists what follows. A
re-cut that fails takes its sessions out of search and opens them
(`carry::cut_again_later`), so the next pass cuts them again. Once a day the
loop also re-cuts any browsing run holding fewer pages than it says
(`browsing::heal`). Sessions cannot be deleted directly.

A message deleted at its source (`deleted_at_source`) is left out of its
conversation like a deleted one.

What a model provider saw before a deletion is governed by that call's retention
terms: on the hosted path, `enforce_zdr` in
[privacy-boundary.md](../build/privacy-boundary.md).

## What leaves the server

The Lite call for a conversation sends what "Titles, summaries and links" lists
to the Lite slot's provider. [privacy-boundary.md](../build/privacy-boundary.md)
has a row for message conversations and one for email threads and AI chats, and
the manual has a section, "Conversations and browsing", in
`docs/setup/sources.md`. Cutting, ids, labels, story arcs and browsing never
leave the server. Nothing on a page marks where work happens.

## What each persona gets

- **Narrative seeker:** a conversation or a thread of email read whole, with a
  title, a summary and headed exchanges, and answers that quote the exchange.
- **Quantified self:** the default is unchanged; pages show no scores, and
  sessions are a unit to measure later, such as time in conversation with each
  person.
- **Tech prosumer:** rename in place, arrow-key stepping, the outline, arriving
  at the exact message, filing that happens without being asked and is undone
  in one tap.
- **Recovery:** what was said, in order, with no counts, streaks or "days since";
  browsing read by no model; story arcs only as suggestions.
- **Data sovereign:** cutting runs on the server, browsing never leaves it, and
  the manual and privacy-boundary.md say what the summaries send.

## What is built

| Slice | What it built | Commit |
|---|---|---|
| 0 | `session-check`, `label-gaps`, `search-eval` | `691c17df2` |
| 1 | Message conversations and exchanges, ids, closing, deletion re-cut | `0f639e9b9` |
| 2 | Lite titles, summaries, headings, `continues` links | `fc45efc36`, `e1597ada1` |
| 3 | The conversation page, redirects, "Part of", a person's conversations | `8f546ddaf` |
| 4 | Search: session ontologies, message headers, hits with their conversation | `7acebf52c` |
| 5 | Audio onto the shape, `carry.rs`, the day article by audio session, `audio-check` | `29346a07d` |
| 6 | Email and AI chat conversations | `a11998f7c` |
| 7 | Filing into threads, story arcs | `2cd619b3b` |
| 8 | Browsing | `97f776437` |
| Audit | Eight defects: deletion, search eviction, retries, scale, browsing kept from the model | `9ab6dbbb9` |
| Audit | Seven smaller defects: the re-cut lock, retries after a failure, lost words, 4am, local-date zones, titling again, removed filings | "fix(sessions): seven smaller audit defects" |
| Conversations | `is_conversation` on message sessions (migration 0140): titles, a person's page and the conversation index take only sessions where two people spoke | "feat(sessions): a conversation needs two people speaking" |
| Audio rule | The loudness cut replaced by the speech-pause rule; `changepoint.rs` and `virtues audio-check` removed | "feat(sessions): audio conversations end when speech stops" |
| Audit | Eleven defects in those fixes: page waits on the lock, retry cap, sender names and the browsing cap in lost words, removed filings across exchanges and merges, and five smaller ones | "fix(sessions): eleven defects an audit found in the smaller fixes" |

Each was tested with invented data; slices 2, 6 and 7 were tried on the real
Lite model through a local virtues-api, and slices 3, 6, 7 and 8 in the browser.

## What is still owed

**Measurements on a real server**, each feeding an open decision: the
browsing gap histogram in `virtues session-check` (the project owner's server
copy has no browsing yet), and a `questions.jsonl` for `virtues search-eval`,
scored before and after.

**Not built:**
- Meeting-tool calls as audio conversations.
- Audio titles, summaries and a page (with Where from the overlapping visit, and
  playback from an exchange).
- On the conversation page: Ask about this conversation, Delete these messages,
  the outline as a sheet on a phone, marking the shared words on arrival, and
  opening from the day page and from search results.
- One view across kinds ("every conversation with David this week").
- Redirects for exchange ids; a thread item for an exchange keeps the old id
  after a merge.
- Search text split at exchange boundaries; email and AI chat hits carrying
  their conversation as message hits do.
- `continues` links for email and AI chats.
- Magnet offers, with the thread agent plan's magnets.

**Seen while indexing real data, outside this plan's code:**
- A search takes seconds while the indexer is embedding, and well under a
  tenth of a second when it is idle: both use the one embedding process.
- The indexer's "last 30 days first" has no upper bound, so every future
  calendar event counts as recent and is embedded ahead of mail, messages and
  conversations.
- Long emails are slow to embed, and a month of them takes far longer than a
  month of messages.

**A smaller defect from the audit:** `day_article.rs` keeps a `Chunk.end` field
nothing reads since slice 5. The other seven are fixed: re-cuts and the
writes that race them take one lock; a failed conversation is handed to the
next pass; a loss is judged by words as well as count; the
fixed label turns at 4am; a day's zone is looked up by its local date; a
cleared title is asked for again at once; a filing you removed stays out.

## Open decisions

None. The questions this plan opened are settled in "The project owner's
decisions". Two of them wait on work elsewhere: telling speakers apart in
audio (decision 14), which is what would split a conversation that runs for
hours, and a real trip to judge nights on travel days.

## Mistakes to avoid

- An id built from times or from the first member changes on a re-cut or a
  backfill.
- Rebuilding a session without evicting its search rows and the model text
  about it keeps deleted words findable.
- Closing a message conversation on the clock alone freezes it before an
  offline collector delivers the rest.
- A day cut with `::date` uses the database's time zone; use the day's zone.
- Renaming a migration placeholder to `.sql` before its SQL is written leaves a
  valid empty migration on disk.
- iMessage timestamps are whole seconds, and reactions are message rows.
- `sqlx::query` is untyped: a new or renamed column needs the sweep in
  `.claude/rules/columns.md`, including `sql_catalog.rs`.
- A query that runs every 15 minutes must be indexed or bounded; slice 8's
  first browsing cut and the passes' change checks were whole-table scans until
  the audit.
- Examples, fixtures and tests use invented people and conversations only
  (`.claude/rules/fixtures.md`). Labels and measurements made on a server stay
  on that server.

## When this ships

- **The release note** says the message search text changed, so every message
  is embedded again by the normal 15-minute drain, the last 30 days first, at
  most two hours a run, with search answering from the old vectors meanwhile.
  Measured on 10,000 invented messages and their conversations: about 66 records
  a second on an Apple M5 Pro's CPU; at the code's estimate of 50 a second,
  100,000 messages take about half an hour of drain time and a million about
  five and a half hours. Conversations add about one record for every five
  messages.
- **This plan is deleted.** The contract (cutting, ids, carrying, closing,
  deletion) moves to `agents/build/sessions.md`, the measurements and the
  audit to a record in `agents/record/`, and what is still owed to a short plan.
  About twenty files cite this one, seven of them migrations, which keep their
  citation and get a pointer in the new home.
