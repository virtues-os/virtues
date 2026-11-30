# Sessions: records grouped into the conversations they belong to

**Status:** Proposed 2026-11-29, revised the same day after an audit. The word,
the page's main choices and three of the plan's decisions are the project
owner's. Slices 0 to 8 are built on wave and have not been run on a real
server.

## Why records need a session

Records arrive at the source's grain: one message, one email, one five-minute
recording, one page visit. People think in larger units: "my messages with David
Okafor on Tuesday evening", "the conversation about the lease", "the hour I
spent looking at flights". Two things need that unit.

- **Reading and navigating.** The project owner, 2026-11-29: "It is also a UI
  concern, user navigating, understanding the themes, contexts, and story arcs
  of their data." Today a message's record card shows that one message, and no
  view in `apps/web` reads a conversation as a whole.
- **Search and the agent.** A message is embedded alone, with the sender's name
  and nothing else. A match hands the model one line of an exchange.

The UI case stands on its own, so a search measurement does not gate this work.
Search is measured alongside each slice.

## Words

- **You** is the person whose server it is. **The project owner** is the
  person who makes product decisions for Virtues; their decisions are quoted.
- **The Lite slot** is the cheapest of the model slots in the slot registry
  (`crates/virtues-registry/src/models.rs`). Which model fills it is a setting
  on each server, and no model id appears in code.
- **Session** is the code word for any rollup of records into a span: a message
  conversation, an audio session, a browsing stint.
- **Conversation** is the word people see, for every session where people talk:
  a message conversation, an email thread, an in-person conversation from audio,
  a call. The project owner, 2026-11-29: "Yes, conversation." Email threads are
  never called threads in the app, because a thread is a container you make.
- **Exchange** is a stretch of back and forth inside a conversation. It is what
  you would quote, and what a thread links.
- A browsing stint, a photo burst or a listening set is a session and not a
  conversation. Each gets its own name and page when it is built.

## What exists today

Read from the code on 2026-11-29.

- **Grouping keys are stored and unused.** Messages and email have
  `conversation_id` (the iMessage chat id, Gmail `threadId`, Outlook
  `conversationId`); messages also have `reply_to_message_id`; AI chats have
  `conversation_id`. No search, embedding or UI path groups by them.
- **Embed text is per row.** `crates/virtues-registry/src/ontologies.rs`: a
  message embeds `'From ' || from_name || ': ' || body`; email embeds subject
  and body, quoted replies included. `search_multi` keeps the best chunk per
  record and returns nothing around it.
- **Three sessionizers exist.**
  - `virtues-core/src/sessionize/audio.rs` cuts audio at changepoints in
    loudness and speaker count and writes `data_audio_session`. Its id hashes
    the session's start and end, and `sessionize_day` deletes and re-inserts a
    whole day, so an id changes whenever a boundary moves.
  - `applets/mac_ingest/sessionize.rs` builds app sessions with state kept in
    Postgres: a focus opens a session, heartbeats keep it alive, a switch, lock
    or idle closes it, `closed_by` says which, and `stale` marks a collector that
    died. This is the pattern for sessions that are still open.
  - `virtues-core/src/api/day_article.rs` joins transcript chunks less than
    `CONVERSATION_GAP_MIN` (10 minutes) apart into a "Conversation" block.
- **Location visits are a fourth rollup**, clustered from points by the
  `entity_resolution` job on a 30-minute cron.
- **Transcriptions are two kinds of row.** The phone's are one row per
  recording (`applets/transcription_resolution/transform.rs`); meeting tools
  write a whole call as one row. The comment in `ontologies.rs` that calls every
  row "the whole conversation" is true only of the second kind.
- **Older iMessage rows may have no conversation id.** `applets/mac_ingest` read
  `chat_guid` where the collector sends `chat_id` until it was fixed.
- **Threads link by URL.** `app_thread_items.url` holds a route such as
  `/record/<table without data_>/<id>` (`api/record_refs.rs`), so a new table can
  be linked without a schema change.
- **A typed detail page has a precedent.** `/bookmark/<id>` leads with what the
  person wrote, and the generic `/record/…` view still shows the raw row
  (`apps/web/src/lib/tabs/registry.ts`).
- **Magnets** in [thread-agent-plan.md](thread-agent-plan.md) match a message's
  or an email's conversation.

## Decisions

The project owner's words, 2026-11-29.

1. **A table per kind.** "I'd lean towards a table per kind but not sure what
   the future of the schema and IR things would look like/change for that/if
   its too much." Leaning. The case is under "Tables".
2. **Titles and summaries on Lite.** "yes, good idea, summary and title on
   lite."
3. **Message boundaries matter and are open.** "not sure, but this is
   important." The measurement and the rule are under "Boundaries".
4. **Threads link the rollup.** "yes, not the raw data records, but the
   aggregate moreso." This plan reads that as conversations and exchanges.
5. **The word is conversation.** "Yes, conversation."
6. **The page.** Chosen from options on 2026-11-29: turns read as a transcript,
   not bubbles; the path sits under the person; no splitting or joining
   boundaries in the first version; the summary is shown by default.
7. **The schema.** Chosen from options on 2026-11-29, before slice 1: a table
   per kind; one exchanges table for every conversation kind; message
   conversations cut by a core job every 15 minutes, with no shared crate; the
   `data_` prefix.
8. **A Lite model files conversations into threads**, 2026-11-30. Asked
   whether a Lite model should file conversations into threads on its own:
   "Automatic threads only", then "and also suggest though". It files into
   threads set to Adding: Automatic and suggests filing into every other
   active thread. See "Threads".

## Which records get a session

| Group | Tables | Session |
|---|---|---|
| A stream with words, to be cut | messages, phone audio | **Message conversation, audio conversation.** The core of this plan. |
| The source gives the container | email, AI chats, meeting-tool transcripts | **Email conversation, AI chat.** A rollup row for title, summary and search; nothing to cut. A meeting-tool call is one audio conversation. |
| A stream with words, not embedded today | web browsing, app sessions | **Browsing stint** in this plan, last slice. App stints later. |
| Points that cluster | photos, listening | Photo bursts and listening sets later, outside this plan. |
| Already a span | calendar event, sleep, workout, location visit, symptom, cycle log | None. These are what conversations overlap. |
| Standalone items | documents, bookmarks | None. The item is the unit. |
| Links between rows | transactions, purchases | None. A purchase to its transaction and a transaction to its visit belong to a normalization plan. |
| Numbers without words | heart rate, HRV, steps, energy, distance, wrist temperature, location points, weather, accounts, assets, liabilities | None. They aggregate by time. |

## Tables

A table per kind fits the registry, the record routes and the SQL catalog,
which all assume one table per ontology. One shared table would need a filter on
each ontology (only `app_pages` does that today), and the model, which reads the
schema at runtime, queries typed columns more reliably than a `kind` column with
a JSON field.

**Shared columns**, the same names in every session table, following
`.claude/rules/columns.md`:

| Column | Meaning |
|---|---|
| `id` | minted once, see "Ids" |
| `started_at`, `ended_at` | the span |
| `participant_ids` | resolved person ids, from `wiki_refs` |
| `content` | the members' text in order, for search |
| `title`, `summary` | written by the Lite slot, NULL until then |
| `summary_model`, `summarized_at` | which model wrote them, and when |
| `is_open`, `closed_by` | as in `mac_ingest/sessionize.rs` |
| `created_at`, `updated_at` | when the server wrote the row |

Kind columns follow: `conversation_id` and `is_group_message` on message
conversations, `subject` on email, `speaker_mode` and `avg_db` on audio.
`member_count` is kept for the model and never shown on a page.

**Exchanges are rows** in one table across conversation kinds: the parent's
ontology and id, the span, a heading, and an id minted the same way. The page
uses them as headings and threads link them. Email messages and AI chat turns
are already addressable rows, so those kinds need no exchange rows.

**Links between sessions** live in one table across kinds: from, to, the kind
of link (`continues` for now), the reason, and who made it (you, a rule, or the
model). Chains of `continues` links are the story arcs. The table is
`wiki_session_links` (slice 2): a link is derived from records, as `wiki_refs`
is, so it takes the `wiki_` prefix and needs no ontology descriptor. It is not
in the SQL catalog yet; the catalog is near its byte budget, and slice 3 decides
whether the model needs it.

**Membership is a rule.** A message conversation is its `conversation_id` and
its span; an exchange is its parent and its span; an email conversation is its
`conversation_id`. No member table, and nothing is written onto raw rows.

**One view across kinds** over the shared columns answers "every conversation
with David this week".

**One home for sessionizers.** Every sessionizer that reads stored rows lives
in `virtues-core/src/sessionize/` and runs from the core: audio, messages, and
the kinds that follow, each beside the others and sharing what they can
(`changepoint.rs`, the gap labels in `labels.rs`). The core job reads what the
syncs wrote, so no applet changes. `mac_ingest/sessionize.rs` stays where it is,
because it builds app sessions from device events as they arrive, a different
job. The day article's 10-minute grouping is deleted in favor of audio
conversations in slice 5.

Each kind costs one migration, one registry entry, one entry in
`sql_catalog.rs`, and one rebuild hook in `api/deletions.rs`
(`rebuild_audio_sessions` is the model).

## Ids

A thread links a conversation or an exchange by URL, so ids must survive every
re-cut.

- **Minted once.** An id is created when a session first appears. It is never
  derived from times or from the first member, because a collector's history
  backfill, Slack and Discord exports, and AI chat imports add older members and
  would change both.
- **Carried by overlap.** A re-cut matches each new session to the old one it
  shares the most members with, and that session keeps the id.
- **Splits and merges.** When a session splits, the half with more members keeps
  the id. When two merge, the one with more members keeps its id and the other
  id redirects to it, so links and thread items still resolve. Exchanges follow
  the same rule inside their parent. The redirects are `wiki_session_redirects`
  (slice 3): a re-cut points an id no session kept at the session holding most
  of its members, moves redirects that pointed at it, and removes them when no
  members are left. Exchange ids get no redirects yet, since nothing links an
  exchange until slice 7.

## Opening and closing

- A session is open while new members can still join it.
- A message conversation closes at the first night boundary after its last
  message, **once the source has synced past that boundary**. A collector that was
  offline (a Mac asleep, a phone without a connection) delivers late, and the
  sync cursor shows it; the clock does not. The state is
  kept in Postgres, as in `mac_ingest/sessionize.rs`.
- A closed session is frozen. It is re-cut only when a member is deleted (see
  "Deleting"), a backfill lands inside its span, or the boundary rules change.
- An open conversation has a fixed label until it closes, such as "Messages with
  David Okafor, this evening".

## Boundaries

### What message timing suggests

These are hypotheses about message timing in general. They shaped the rule
below, and slice 0 checks them on any server before the rule is relied on.

- Gaps between messages in a conversation, on a log scale, peak at seconds:
  replies back and forth.
- From about a minute to a few hours the counts fall off steadily, with no
  valley inside a day, in one-to-one and group chats alike.
- The clear break is overnight. For most busy chats a per-conversation fit puts
  its valley between one day and the next.
- Because there is no valley inside a day, the number of sessions changes
  smoothly as a fixed threshold moves from minutes to hours. No threshold is
  natural, so the exchange gap is a choice to be checked against labels.
- A server may have recorded sleep for some nights and not others, so sleep
  cannot be the only overnight split.
- Reactions (tapbacks) are rows of their own and crowd the short gaps.

### Message rule for the first version

This applies to every source in `data_communication_message`: iMessage and SMS
from the Mac collector, and Slack and Discord imports.

1. **A conversation is a conversation-day.** It splits at a recorded sleep start
   between two messages, or at 4am in your time zone when there is none. The
   day is yours, as `sessionize_day` already handles for audio.
2. **Exchanges split at a shorter gap**, about an hour as a starting default.
   Each server fits its own gap from its own history, because people text at
   different paces and a default tuned on one person's messages would not fit
   another's. A labeling tool, which any server can run, shows a few hundred
   gaps and asks "same conversation" or "new one". The labels stay on that
   server and never enter the repo. Cuts are scored with Pk (Beeferman,
   Berger and Lafferty, 1999) and WindowDiff (Pevzner and Hearst, 2002).
3. **Reactions are left out of the gap rule** and kept as members.
4. **Group chats split the same way.** Untangling topics that interleave in one
   group chat is out of scope.

The per-conversation valley fit is left out. For most chats it lands on the night
split, so it adds work for few cases. The labels can bring it back.

### Other kinds

- **Email:** the thread is the conversation. Strip quoted replies and signatures
  before embedding. A thread revived after a long gap starts a new conversation
  (decision 4). Senders that `is_automated_address` flags get a row and no
  summary. That function is private to `entity_resolution/people.rs` today
  and moves into the shared crate.
- **Audio:** the existing changepoint, with more boundary features: a change of
  visit, calendar meeting edges, call start and stop from the Mac app's call
  recording, and long VAD silences. A meeting-tool call is one conversation.
- **AI chats:** the conversation. A user turn and its answer embed together.
- **Browsing stints:** a run of page visits cut at a long gap or a change of
  app.

## Titles, summaries and arcs

- When a conversation closes, one Lite call writes its title, a summary of one
  to three sentences, and a heading for each exchange. It goes through the slot
  registry, with no model id in code.
- Conversations with fewer than three messages get the fixed label and no call.
- The call also sees the previous conversation with the same people and may
  propose a `continues` link with its reason. It never merges sessions, so no id
  is lost to a model's judgment.
- A title is written once. A session that grows keeps its title unless you have
  not opened it yet. Opening the page sets `opened_at` (slice 3). A title you
  give it (`is_title_yours`) stays through every re-cut and the Lite call
  never writes over it; clearing it gives the conversation back to the model.
- The summary describes what happened and who was there in plain sentences about
  "you". It does not judge, score or diagnose.
- A chain of `continues` links about one subject that no thread holds is a
  thread suggestion with its evidence attached, through the morning pass in
  [thread-agent-plan.md](thread-agent-plan.md).

## Without a model

Boundaries, ids, exchanges, fixed labels and links made by rules need no model.
A server with no Lite slot configured, a model that fails, or a spending cap
that has been reached still has every conversation, its page and its search
document. The conversation stays untitled, its fixed label shows instead, and
the Lite call is retried later without blocking anything else.

## The conversation page

**The project owner's choices:** the word, turns as a transcript, the path under
the person, no boundary editing in the first version, the summary shown. The
rest of this section is proposed.

`/conversation/<id>` is a typed detail page; `/record/message_session/<id>`
still shows the raw row.

1. **Page bar.** The path is `David Okafor › Tuesday evening`; a group chat sits
   under the group's name. The last segment is the title, renamed in place.
2. **Header.** Labeled property rows: Title (serif, renamable); With (person
   pills); When, in words ("Tuesday, 7:40 to 10:15 pm"); Where, only for
   in-person and audio, from the overlapping visit; How (iMessage, Mail, In
   person, Call); In (thread pills and Add to thread). No counts and no "last
   talked N days ago".
3. **Summary.** In the serif under the header. A fold says your server wrote it.
4. **The conversation.** Exchange headings with a time ("9:40 pm · The flight
   times"). Turns as a transcript: the words in the serif, the speaker's name in
   muted Avenir only when it changes, your turns set apart by ink. Photos inline
   through the photo resolver. Reactions as a small mark after their message.
   Audio plays from any exchange. Email shows one section per message, with
   quoted text folded.
5. **Outline.** The exchange headings in the margin (`TableOfContents`); a sheet
   on a phone.
6. **Arrival.** Opened from a citation or a search hit, the page scrolls to the
   message and highlights the shared words, as the record card does.
7. **After the conversation.** Earlier and Later with the same people, stepped
   with the arrow keys; Continues links; one "That evening" line to the day
   page.
8. **Actions** (⋯): Add to thread, Rename, Copy link, Ask about this
   conversation (chat beside it in a split), Show the records, Delete these
   messages through `api::deletions` with a confirmation that names what goes.

It is opened from a message's record card ("Part of: <title>"), a person page's
conversations, the day page, thread items, and search results grouped by
conversation.

## Search

- Each session table is a searchable ontology. Embed text: a fixed header (kind,
  who, your local day), then title, summary and `content`, windowed at
  exchange boundaries.
- Raw rows keep their own vectors for exact citation, with a header naming who
  and how ("iMessage with David Okafor").
- `semantic_search` returns a raw-row hit with its conversation: title, summary
  and the exchange around the hit, capped in tokens. The model cites the
  messages, never the summary alone.
- Results are collapsed so one conversation fills at most two slots.
- Changing a row's embed text changes its `doc_hash`, so every message
  re-embeds. Slice 4 measures what that costs on a server and says it in the
  release note.
- A labeled set of questions that need context ("what did David and I decide
  about the trip") is scored before and after each slice.

## Threads

Thread items link conversations and exchanges, never single messages. A magnet
on a conversation id files that conversation's sessions.

The Lite call that writes a conversation's title and summary also names the
active threads the conversation is about, each with a one-line reason and the
exchange it is in. It is sent each active thread's name and description, and
nothing else about the thread (decision 8):

- **A thread set to Adding: Automatic.** Your server files the conversation
  or the exchange. The item shows its reason ("Filed: about the lease
  renewal") and is removed in one tap.
- **Any other active thread.** The match becomes a `file` suggestion and
  passes the gate in [thread-agent-plan.md](thread-agent-plan.md).
- **Magnets.** After you accept a few filings from the same conversation or
  person, your server offers the magnet behind them.

Magnets stay exact rules beside this. The thread agent plan says filing by
embedding similarity was cut; this files by the Lite call's reading of the
conversation, and that plan's magnet section needs a line saying so. Conversations sit
beside day events, not inside them: `wiki_events` is a gapless sequence, and a
conversation can overlap several events. Overlap in time is how a conversation
page finds its place and what else was happening.

## Deleting

Titles, summaries, exchange headings, `continues` reasons, `content` and the
search vectors are all made from message text. Deleting any member, through
`api::deletions` as every removal of a `data_*` row is:

1. clears the session's title, summary and exchange headings, the reasons on
   its links, and its `content`;
2. drops its vectors and its exchanges' vectors from the search index;
3. rebuilds the session from the members that are left, and writes new text
   only from them;
4. removes the session, its exchanges and its links when no member is left. A
   redirect never points at a deleted session, and a thread item that pointed
   at one is removed as other deleted records' items are.

What a model provider saw before the deletion is governed by the retention terms
of that call: on the hosted path, `enforce_zdr` in privacy-boundary.md.

## What leaves the server

Boundaries, ids, labels and links made by rules are computed on the box.
Titles, summaries, exchange headings and proposed links send the members' text
and the participants' names, both sides of the conversation, to the Lite slot's
provider. The nightly day write-up already sends message text, but this is a new
use and a stored result, so slice 2 added a row to
[privacy-boundary.md](../build/privacy-boundary.md) and a line to the manual
(`docs/setup/sources.md`, the Mac source). A sender with no contact name is a
phone number or an address, and is sent as "Them". Nothing on a page marks it.

## What each persona gets

- **Narrative seeker:** a conversation read whole, with a title, a summary and
  headed exchanges, and answers that quote the exchange instead of a stray line.
- **Quantified self:** the page shows no numbers and the default is unchanged.
  Sessions give replies and the person page a unit to measure, such as time in
  conversation with each person.
- **Tech prosumer:** rename in place, arrow-key stepping, the outline, and
  arriving at the exact words.
- **Recovery:** a setback reads as what was said, in order, and arcs show how it
  went over weeks. No counts, streaks or "days since".
- **Data sovereign:** boundaries run on the box, the manual says what the
  summaries send, and nothing on a page marks it.

## Slices

0. **Groundwork. Tools built 2026-11-29, not yet run on a real server.** Three
   hidden commands in `virtues-core/src/cli/`, each keeping what it writes in
   the state root's `evals/` (`.eval-state/` in a dev checkout, gitignored):
   - `virtues session-check [--days N]` (`session_check.rs`) prints, as
     aggregate counts only, rows and missing conversation ids per message,
     email and AI chat source, histograms of the gaps between messages, and a
     line per timing hypothesis: replies peak at seconds, no valley between a
     minute and six hours, a break before overnight gaps, where busy
     conversations' own valleys fall, and how much of the nights recorded sleep
     marks.
   - `virtues label-gaps [--count N]` (`session_check.rs`) samples gaps evenly
     from a minute to a day, shows three messages either side, and appends
     same or new to `message-gaps.jsonl`.
   - `virtues search-eval [--set FILE] [--k N]` (`search_eval.rs`) scores
     `search_multi` against `questions.jsonl` (each line a question and the
     record links a good answer needs), prints hit rate, mean recall and mean
     reciprocal rank, saves the run, and prints the change since the last run.
   The transcription comment in `ontologies.rs` is corrected. Left for a real
   server: run the check, label gaps, and write the question set. The shared
   sessionizer crate moves to slice 1, where the message sessionizer gives it a
   second user.
1. **Message conversations. Built 2026-11-29, not yet run on a real server.**
   Migration 0124 adds `data_message_session` and `data_session_exchange`.
   `sessionize/messages.rs` cuts each conversation at nights (a recorded sleep
   start of three hours or more, else 4am in that day's time zone) and into
   exchanges at the exchange gap (`VIRTUES_EXCHANGE_GAP_MINUTES`, else fitted
   from 30 or more gap labels, else an hour), with reactions left out of the
   gap. Ids are minted and carried by overlap; a piece that lost members drops
   its title, summary and heading. A session closes at the night after its last
   message once its source has delivered a later message, or 48 hours after.
   The pass runs every 15 minutes from the server (new and edited messages, open
   sessions, changed sleep) and as `virtues sessionize-messages` from the start;
   a deletion of messages re-cuts the span (`api/deletions.rs`), and sessions
   cannot be deleted directly. Both tables are in the registry and the SQL
   catalog, with no lane and no embedding yet. Fixed labels move to slice 3,
   where a page first shows them.
2. **Titles, summaries, headings and `continues` links. Built 2026-11-30, not
   yet run on a real server.** `sessionize/summaries.rs`
   asks the Lite slot once per closed conversation with three or more turns
   (reactions left out) and no title. The background pass takes the newest 25
   that ended in the last two weeks after each cut, and asks about them in the
   order they happened, so a conversation is titled before the one that may
   continue it. `virtues summarize-conversations [--days N] [--limit N]` reaches
   further back. The call sends each exchange's turns, each held to its share of
   about 16,000 characters, and the previous titled conversation in the same
   chat. It writes the title, summary, model, the exchange headings, and a
   `continues` link with its reason when the model gives one. A write checks
   the conversation still has the span and members the model read. A failed or
   unreadable answer sets `summary_tried_at`, and the pass asks again a day
   later. Migration 0126 adds `wiki_session_links` and that column. A re-cut
   removes the links of a session that is gone and clears the reasons on the
   links of one that lost members. The privacy row and the manual line are
   written. Tried on the Lite slot's model through a local virtues-api, on
   invented chats: a plan carried over two evenings, a group, a hard
   conversation, a sender with no contact name, and a long chat that gets
   clipped. The first prompt guessed pronouns from names and wrote "tomorrow",
   so the prompt now forbids both, and an answer that still uses a gendered
   pronoun is asked for once more. Three runs after that had no slips; a
   conversation cost about $0.0001 to $0.0006.
3. **The conversation page. Built 2026-11-30, not yet run on a real server.**
   Checked in the browser against invented chats on a scratch database.
   Migration 0127 adds `wiki_session_redirects`, `is_title_yours` and
   `opened_at`. `api/conversations.rs` serves `/api/conversations/:id` (GET,
   which follows a redirect and marks the page opened; PATCH renames),
   `/api/messages/:id/conversation` and `/api/wiki/person/:id/conversations`,
   and names conversations for tabs and pills (`refs.rs`). A conversation with
   no title shows a fixed label from its day and part of day in that day's
   zone ("Tuesday evening"). `ConversationView.svelte` has the title, With,
   When and How, the summary with a fold saying a model wrote it, exchange
   headings with their time, turns as a transcript (your words a step lighter
   in ink, the speaker's name only when it changes), pictures from the message
   attachments route, tapbacks as a line under their message, the outline in
   the margin, arrival at `?at=<message id>`, Continues links, Earlier and
   Later on the arrow keys, and a line to the day page. It is renamed in place
   from the page bar or a tab. A message's record card and record page say
   "Part of" with a link that arrives at the message, and the person page lists
   that person's conversations above the record. Left for later: Where (it
   needs audio, slice 5), In and Add to thread (slice 7), Ask about this
   conversation, and Delete these messages.
4. **Search. Built 2026-11-30, not yet run on a real server.**
   `message_session` is searchable once closed: "Messages with <people>, <day
   in the home zone>", then the title and summary when written, then the turns,
   in the indexer's usual word windows (windowing at exchange boundaries is not
   built). A re-cut that removes a session evicts its search rows. A message's
   embed text is now "iMessage with David Okafor" and a line "You: Sure":
   how it was sent, who the chat was with (resolved people, else the sender),
   then the sender and words. It carries no date, so changing the home zone
   re-embeds only sessions. `semantic_search` maps "message", "messages",
   "text" and "sms" to messages and their conversations, asks the engine for
   twice the results, keeps at most two per conversation, and gives each
   message hit a `conversation` object: its ref, label, summary, exchange
   heading and up to four turns either side of the hit, held to 1,200
   characters (`api::conversations::around_messages`). A conversation hit's
   ref is `/conversation/<id>`. A test runs every searchable ontology's embed
   text against the real schema.

   **The re-embed, for the release note.** The new message text changes every
   message's `doc_hash`, so every message is embedded again by the normal
   15-minute drain, the last 30 days first, at most two hours a run. Search
   keeps answering from the old vectors until each message is rewritten, and
   nothing has to be run by hand. Measured with `virtues reindex` on 10,000
   invented messages and their 1,361 conversations (12,138 records) through
   llama-server with EmbeddingGemma 2 on CPU: 185 seconds, about 66 records
   a second on an Apple M5 Pro. A server's CPU is slower; the code's own
   estimate is about 50 a second, so 100,000 messages take about half an hour
   of drain time and a million about five and a half hours, spread over the
   drain's runs. Conversations add about one record for every five messages.
5. **Audio onto the shape. Built 2026-11-30, not yet run on a real server.**
   Migration 0130 renames `chunk_count` to `member_count` and gives
   `data_audio_session` the shared columns (people, title, summary and who
   wrote it, open and closed, your title, opened). `sessionize_day` now keeps
   each session's id through a re-cut by the chunks two cuts share, redirects
   an id it merged away, and drops a model's text from a session that lost a
   chunk. The carrying, redirects, links and search eviction moved out of the
   message sessionizer into `sessionize/carry.rs`, which both kinds use.
   Sessions with speech are searchable ("Recorded conversation, <day>", then
   the stitched chunk summaries). The day article groups its transcripts by
   the audio session holding each chunk and cuts the day's sessions itself
   before reading; the ten-minute rule is deleted. Nothing writes audio titles
   or summaries yet, and the conversation page does not open audio sessions.

   **The added boundaries are measured, not on (the project owner, 11-30:
   "Measure first").** `virtues audio-check [--days N]` prints, as counts
   only, how often a change of place (location visits), a meeting's start or
   end (a timed calendar event with someone invited, not declined), and a
   silence of 30 minutes or more (a gap, or a run of chunks with no speech)
   would cut, and how many of those cuts today's changepoint already makes
   within a chunk. Call start and stop has no source yet: no call recordings
   reach the server. Turning any boundary on waits for the numbers from a real
   server.
6. **Email conversations and AI chats. Built 2026-11-30, not yet run on a
   real server.** The project owner's picks, 11-30: revived threads "Measure
   first", AI chats "Pairs as exchanges", scope "your recommendation" (titles
   and summaries, and the page). Migration 0132 adds `data_email_session` (one
   per thread, with `subject` and `is_automated`) and `data_ai_chat_session`
   (one per imported chat), and lets `data_session_exchange` hold AI chat
   exchanges: a question and the answers to it. `sessionize/threads.rs` rolls
   both up from their `conversation_id`, carries ids like the other kinds,
   splits each email's quoted replies and signature off its own words, and
   marks a thread only automated senders wrote to (`is_automated_address`
   moved to `virtues_helpers::handles`). A conversation closes a day after its
   last member. `sessionize::Kind` names the three kinds; one background loop
   (`sessionize::spawn`) keeps all three current and titles what closed. The
   Lite call takes an email thread email by email (no headings) and an AI chat
   exchange by exchange; an automated thread gets no call, and one email or
   one question and answer is enough for a call. Both kinds are searchable
   once closed, and their search hits link to the conversation page, which
   shows an email thread one section per email with the rest of each email
   folded, and an AI chat question by question. "Part of" covers emails and
   AI chat turns (`/api/conversations/of/:id`), a person's conversations
   include email threads, and deleting an email or a turn re-cuts its
   conversation. `virtues session-check` adds a histogram of the gaps inside
   email threads and how many conversations a 7, 30 or 90 day split would
   add. The semantic search domain "email" now means email; it pointed at
   messages before. Tried on the real Lite model with invented threads and
   chats; not run on a real server.
7. **Threads. Built 2026-11-30, not yet run on a real server.** The project
   owner's picks, 11-30: magnets "Leave to that plan", arcs "Simple rule now".
   Thread items link a conversation (`/conversation/<id>`) or one exchange
   (`/conversation/<id>?exchange=<id>`, which the page scrolls to). The Lite
   call is shown up to 30 active threads by name and `instructions` and
   answers which the conversation is about, with a reason and optionally the
   exchange; a thread set to Adding: Automatic gets the item
   (`added_by = 'model'`, with the reason), any other a `file` suggestion
   through the gate. Migration 0136 adds `app_thread_items.reason`, lets
   `added_by` be `model`, and lets a thread suggestion's `source` be `arc`. A
   thread's list shows a filed conversation with "Filed: <reason>" and a
   Remove; the conversation page has an In row and Add to thread. A re-cut
   moves thread items with a merged id and removes them with a gone one
   (`sessionize::carry`). `sessionize::arcs` suggests a thread, at most one a
   day, for a chain of three or more conversations linked by `continues` that
   no thread holds, named after the newest, with the conversations as
   evidence; accepting files them. Magnets are not built here: they come with
   the thread agent plan, which now says the model's filing stands beside
   them. Tried on the real Lite model with invented threads and email; checked
   in the browser. Removing a filed conversation does not stop a later
   re-title (after a lost member) from filing it again.
8. **Browsing stints. Built 2026-11-30, not yet run on a real server.** The
   project owner's picks, 11-30: the word "Browsing", "No model", "30 min,
   then measure". Migration 0137 adds `data_browsing_session` (no summary
   columns; `domains` holds the top sites). `sessionize/browsing.rs` cuts page
   visits where no page came for the browsing gap (30 minutes,
   `VIRTUES_BROWSING_GAP_MINUTES`) or another app held focus for five minutes
   between two pages (`data_activity_app_session`, browsers excepted), carries
   ids, keeps only your own title, and runs in the background loop. A run is
   "Browsing, Tuesday evening" until you rename it, searchable on the server by
   its day, top sites and page titles once closed, and opens at
   `/browsing/<id>` (`BrowsingView.svelte`, `api/browsing.rs`) with its pages
   in order, Earlier and Later, the threads holding it, and Add to thread.
   `carry::page_base` lets thread items follow merges for every kind with a
   page. `virtues session-check` adds a histogram of the gaps between pages
   and how many runs a 10, 20, 30 or 60 minute gap makes. The semantic search
   domains "browsing", "web" and "history" mean runs of browsing. Deleting pages
   re-cuts their runs at once (`api/deletions.rs`), and once a day the loop
   re-cuts any run holding fewer pages than it says (`browsing::heal`).

   **Audit fixes, 2026-11-30.** An end-to-end audit found eight defects,
   fixed together: messages deleted at their source stayed in their
   conversation (now skipped everywhere); a session that lost members kept its
   search text until re-embedded (now evicted at once, browsing included);
   model text about a session outside its row survived a deletion (a filed
   item's reason, open `file` and arc suggestions now go with it); a failed
   re-cut after a deletion was never retried (`carry::cut_again_later` opens
   the sessions and takes them out of search, and `rebuild_span` keeps going);
   browsing reached the chat model through `semantic_search` (now left out of
   that tool; the manual says so); the first browsing cut was quadratic (away
   spans merged and binary-searched); the passes scanned whole tables every 15
   minutes (migration 0138 indexes `updated_at` and each source's newest
   message, the passes read `updated_at` only, the browsing check runs once a
   day); a failed title call was retried on every new message in its chat (the
   stamp now survives a re-cut). The privacy-boundary rows for email, AI chats
   and thread names landed with them. The rest of the audit, this plan's stale
   text first, is still to do.

## Open decisions

1. **The exchange gap.** The labels decide.
2. **When a revived email thread** becomes a new conversation. Each thread is
   one conversation until `virtues session-check`'s email gap histogram has
   been read on a real server (the project owner, 11-30: "Measure first").
3. **Speaker continuity in transcription:** pass the previous chunk's summary
   and speakers into the next chunk's call, at a higher cost per chunk.
4. **Conversations of one or two messages:** a row for each (built that way,
   simpler membership and linking) or none.
5. **Travel.** A night falls at 4am in the zone the day is windowed in, so a
   flight that crosses zones moves it. Whether that needs more is open until a
   real trip shows it.

## Traps

- An id built from times or from the first member changes on a re-cut or a
  backfill. `data_audio_session` does the first today.
- A message backfilled into a span while another member of it is deleted
  leaves the member count unchanged, so the session keeps its title. The
  deletion re-cuts at once, which makes this rare.
- Renaming a migration placeholder to `.sql` before its SQL is written leaves a
  valid empty migration on disk. Write the SQL first, then rename.
- A day cut with `::date` uses the database's time zone. Use your day, in your
  time zone.
- Rebuilding a session after a deletion without first clearing its summary,
  headings and vectors keeps the deleted words searchable.
- Closing on the clock instead of the sync cursor freezes a conversation before
  an offline collector delivers the rest of it.
- iMessage timestamps are whole seconds, which shows as steps in short-gap
  histograms.
- Reactions are message rows.
- `sqlx::query` is untyped. A new or renamed column needs the sweep in
  `.claude/rules/columns.md`, including `sql_catalog.rs`.
- Examples, fixtures and tests for this plan use invented people and invented
  conversations only (`.claude/rules/fixtures.md`). Labels made on a server
  stay on that server.
