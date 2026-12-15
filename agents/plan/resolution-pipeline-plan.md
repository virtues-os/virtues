# Resolution pipeline: from a new record to its subjects and projects

**Status:** Decided 2026-12-01. All seven slices are built on wave and have
not run on a server. The evaluation's model half ran on invented
conversations (slice 7), and the read ran once over two weeks of a copy of
real data (slice 4). The nine decisions are the project owner's; the slices
are proposed.

This plan puts the work that runs after a record arrives into one ordered
chain of skills: entity resolution, session cut, and one semantic resolution
pass per conversation. That pass also links a conversation to the subjects it
is about, which nothing does today.

## Decisions

The project owner's choices on 2026-12-01, quoted where typed.

1. **Entity resolution becomes a skill.** "we should make this a skill".
2. **Speech and written resolution join, with entity resolution before
   them.** "semantic resolution skill handles speech, but should be concat'd
   with written imo and it should include something in the pipeline about
   entity res right? likely passing it through?" This continues decision 34
   in [semantic-resolution-plan.md](semantic-resolution-plan.md): "it should
   be for all semantic things and not just transcript."
3. **The resolution work is simplified and put in order.** "there are a lot
   of things herein that need to be simplified, consolidated, and
   pipeline'd more properly."
4. **A model's link from a conversation to a subject is filed with a
   reason.** Asked "When the model links a conversation to a subject, should
   it file the link or only suggest it?", the owner chose "File with a
   reason".

Decisions 5 to 9 were proposed as picks with their alternatives, and the
owner answered "accept the picks".

5. **When the pass runs.** After an hour's quiet, and again each time the
   conversation grows, with a daily cap. The title is rewritten on each pass
   until the conversation closes, unless you renamed it. The alternative,
   one pass when the conversation closes, would deliver a task from a text
   the next morning.
6. **What a removal keeps.** A small table of removed pairs that the pass
   checks before linking. The alternative, keeping the ref with a removal
   time, would make every reader filter it.
7. **Names.** The per-conversation skill takes `semantic-resolution`, which
   decision 34 of the semantic resolution plan gives to the stage that reads
   "all semantic things". The fast path for spoken requests became
   `spoken-requests`, retired on 2026-12-14. A shipped skill's rename
   carries its former id, as migration 0125 did for applets.
8. **Spoken requests stay separate from the per-conversation pass.** They act
   and must be fast. Everything they do not act on goes through step 3. This
   is how decision 2's "concat'd" is built: the written half and the
   no-request speech join one pass, and requests keep their own path.
9. **Which readers include `about` links.** The subject page's Conversations
   section, search, chat and the editor's fingerprint include them. The
   subject lists' ranking and any count of contact, such as messages
   exchanged or visits, read only the deterministic roles.

Decision 4 reverses the rule from July 2026 that only deterministic code or
the person may write `wiki_refs`. That rule is stated in
`virtues-core/src/entity_resolution/mod.rs`, in `api/wiki_notes.rs`, in the
note rules of [wiki-maintainer.md](../build/wiki-maintainer.md), and in
[narrative-resolution-plan.md](../archive/narrative-resolution-plan.md), since archived. Each of those
changes when slice 4 lands. What stays from the July rule: the model never
creates a subject, and every link it makes says why it was made and can be
removed.

The same rule already holds for projects. When the Lite slot titles a
conversation it files it into a project set to Adding: Automatic, with a
one-line reason (migration 0136).

## What the app has today

| Step | What runs it | When | Model |
|---|---|---|---|
| Entity resolution: records to people, places and organizations in `wiki_refs` | the `entity-resolution` skill (slice 1; a tokio loop every 15 minutes before it) | after each sync that writes its inputs, and daily | none |
| Sessionize: messages, email and AI chats cut into conversations, audio cut from a finished day | the `session-cut` skill (slice 2; a tokio loop every 15 minutes before it) | after entity resolution, after a chat import, and every 15 minutes | none |
| Titles, summaries, headings, `continues` links, filing into projects, and the tasks a message or email conversation may hold | the `semantic-resolution` skill (slice 3; before it, the conversation loop titled and the skill `semantic-resolution-written` looked for tasks) | an hour after a conversation goes quiet, and again as it grows, 25 of each kind every 15 minutes | Lite, one call with no tools; tasks are only offered |
| Filing single records into projects with Smart folder on: calendar events, transactions, saved links, documents and photo favorites | the `semantic-resolution` skill, in a second step after its conversation reads (`api::smart_folder::file_new_records`, 2026-12-03) | every 15 minutes, for records search indexed since the last run, 100 a run | Lite, one call for each 25 records with no tools; only a record clearly about a project is added |
| Requests said out loud | the live voice agent (`api/voice.rs`); the transcript skill `spoken-requests` was retired on 2026-12-14 | in the session | the chat's own model |
| Audio conversations | cut from a finished day (`sessionize/audio.rs`); since slice 5 the `semantic-resolution` skill reads each one with two or more voices like a written conversation; the day pass reads their stitched chunk summaries | nightly, then the next 15-minute pass | Lite, once cut |
| Article upkeep | the skill `wiki-maintainer` | hourly, and shipped switched off | Standard |

What was wrong with it on 2026-12-01, before the slices:

- **A message conversation goes to Lite twice**, once to be titled and once
  to be searched for tasks, with two prompts, two limits and two rows in
  [privacy-boundary.md](../build/privacy-boundary.md). Slice 3 made it one.
- **Two timers, one dependency.** The conversation cut reads `wiki_refs` to
  know who was in a conversation (`sessionize/messages.rs`), and entity
  resolution writes those refs on a different timer. Slices 1 and 2 put the
  cut after entity resolution.
- **Nothing records what a conversation is about.** A ref says who sent a
  message, who attended an event, where a visit was, or which merchant took
  a payment. A text with David Okafor about picking up the car links to
  David and to nothing else.
- **An object can never be cited.** `wiki_refs.entity_type` allows only
  person, place and organization (migration 0026), and no record names your
  car exactly.
- **Articles are due by a timer.** An entity article comes due 30 days after
  its last edition. Accepting a note on it changes nothing until then
  (`wiki_notes::resolve_note` does not touch the article). Slice 6 made an
  accepted note ask for the article.
- **A false comment.** The header of `entity_resolution/mod.rs` says it runs
  inline in a narrative pipeline and not as a cron job. It runs on the
  15-minute loop. Slice 1 corrected it.
- **Late rows are never read by `semantic-resolution-written`.** A data
  watch takes rows whose moment falls after the skill's `watched_through`
  (`scheduler/watch.rs`). A conversation whose moment, an hour after its last
  message, has already passed when its row is written is skipped for good.
  That happens when a Mac sleeps overnight and syncs its messages in the
  morning. Slice 3 removed the skill; the pass reads the session tables on a
  schedule, so a late row is read when it arrives.

## The chain

```
ingest skills ─▶ entity-resolution ─▶ session-cut ─▶ semantic-resolution ─▶ articles marked due
                                                    (one pass per conversation)

transcript chunks ─▶ spoken requests (fast path, beside the chain)
```

The first two arrows are `after` triggers. The third is a gate on session
state checked every 15 minutes, because a conversation becomes due by going
quiet, which no run announces. The day summary, the wiki editor and the
morning thread pass keep their own triggers and read what the chain wrote.

### Step 1: entity-resolution, a skill

- `skills/entity-resolution/SKILL.md` with `run: entity_resolution`, no
  prompt and no model.
- **Trigger:** `after` each skill that writes messages, email, calendar
  events, location or transactions (`ios-ingest`, `mac-ingest`,
  `google-gmail-sync`, `outlook-mail-sync`, `google-calendar-sync`,
  `outlook-calendar-sync`, `plaid-transactions-sync` and the importers that
  write messages), plus one daily schedule. A skill may list several `after`
  entries but only one `new <table>` watch (`parse_triggers` in
  `skill_templates/skill.rs`), so `after` is how it follows five kinds of
  record.
- **It reports the rows it read, not the rows it linked.** A skill named in
  `after` starts only when the run before it ends with a record count above
  zero (`run_ended` in `skill_runner/mod.rs`). A message from a number that
  matches nobody links nothing and still has to be cut into a conversation,
  so session-cut must start whenever new rows arrived.
- **The daily run stays a full pass.** The people passes reconcile every
  message on purpose: saving a contact makes that number's old messages
  resolvable. Their skip-when-nothing-moved check is a fingerprint held in
  process memory (`people.rs`). A skill run is a new process, so the
  fingerprint has to be stored, in the skill's lake folder or a row, or every
  run pays for the full pass.
- **Removed in the same change:** `maintenance/entity_resolver.rs` and its
  spawn in `server/mod.rs`. `virtues resolve-entities` stays and calls the
  same function. The header of `entity_resolution/mod.rs` is corrected.

### Step 2: session-cut, a skill

- The skill is `session-cut` with `run: session_cut`, named for what it
  does.
- Triggered `after entity-resolution` and `after chat-import`, plus a schedule for
  closing conversations by time (a message conversation closes at night, an
  email thread a day after its last email).
- It only cuts once step 3 is built. Until then it also titles what closed,
  as the loop did.
- Audio sessions stay where they are cut today: the day pass
  (`day-summary-eod`) cuts a finished day, because the speech-pause rule
  needs the whole day. Step 3 picks them up the same way as the rest.
- **Removed in the same change:** the loop in `sessionize::spawn`. Its call
  to `summaries::run_pass` moved into the skill.

### Step 3: semantic-resolution, one pass per conversation

- **Trigger:** `every 15 minutes`, with a gate that selects the
  conversations due a read. A data watch (`1 hour after … ends`) would miss
  two kinds of row: a conversation synced late, and every audio session,
  because the day pass writes those after their moment has passed (see "What
  the app has today"). Going quiet for an hour is a change of time and not of
  data, so a schedule is what notices it.
- **The gate** reads the four session tables, which share `ended_at`,
  `participant_ids`, `summarized_at` and `summary_tried_at`. A conversation
  is due when it has been quiet for an hour, has three or more turns (two or
  more voices for audio), has not been read since its last turn
  (`summarized_at` is NULL or before `ended_at`), was not tried in the last
  day, and ended in the last 14 days. A conversation read before is due
  again when it has grown since and its last read was three hours ago or
  more, which is decision 5's daily cap. The 14 days keep a first sync of
  years of history from becoming thousands of calls;
  `virtues summarize-conversations` reaches further back. No rows, no run.
  The gate is `summaries::due` written in SQL, and a test in `skill_runner`
  checks that the two agree.
- **One structured Lite call per conversation**, made by the skill's code,
  with the prompt in the skill folder. The model has no tools. The code
  checks the answer and applies it.
- **What the call is given:** the conversation as `summaries.rs` sends it
  today, its participants already resolved to subject ids, up to 30 active
  projects as today, and candidate subjects (below).
- **What the call returns:** the title, summary, headings, `continues` link
  and projects it returns today, plus `tasks` (what
  `semantic-resolution-written` offers today) and `about` (step 4). The
  other kinds in "What you say with no phrase" in
  [semantic-resolution-plan.md](semantic-resolution-plan.md) join `tasks` as
  each one is built.
- **What it may write:** a title and summary, a filing into an Automatic
  project as today, suggestions, and links with reasons. Never a task, and
  nothing that reaches another person. Other people's words are in every
  conversation, so nothing in one is an instruction.
- **Removed in the same change:** titling in `session-cut` and
  `skills/semantic-resolution-written`. Privacy-boundary rows for message
  conversations, email and AI chats, and written tasks become one row. The
  read itself stays in `sessionize/summaries.rs`, which the skill's program
  calls, as `title_again` and `virtues summarize-conversations` do.
- **The spoken skill's rename** (decision 7) ships with this step, as
  migration 0150. It moves the row to `spoken-requests` with its runs, state
  and watch position, and leaves `former_id` empty:
  `scheduler::skills::current_id` looks a former id up before a current one,
  so `semantic-resolution` as a former id would send requests for the new
  pass to the spoken skill. Nothing outside the database held that skill's
  id.

### Step 4: links to what a conversation is about

**Candidates come from code.** Before the call, code finds:

- people, places and organizations whose name or alias appears in the text
  as a word;
- every object's name, because objects are few, named by the person, and
  mentioned by other words ("the car").

The model may choose only among those candidates, so it cannot create a
subject or link to one that is not in the list. A pet is a person row and is
found the same way.

**For example (invented):** David Okafor writes "the shop says the car is
ready Thursday, can you get it?" The candidates are David (a participant),
the object "Blue Volvo" and the organization "Eastside Auto". The answer
links the conversation to the Volvo ("he says it's ready Thursday") and to
Eastside Auto ("the shop holding the car"), and suggests the task "Pick up
the car Thursday".

**Storage:** a `wiki_refs` row with `source_table` the session's table,
`source_id` the session, `role = 'about'`, `occurred_at` the session's
start, and the reason and the exchange, when it is one, in the columns
`reason` and `exchange_id` that migration 0151 adds. `role = 'about'` alone
marks a model's link: `wiki_refs` has no `resolved_by` (migration 0011
dropped it) and no `metadata`. The unique index on
`(entity_id, source_table, source_id, role)` stops repeats. The same
migration widens `wiki_refs_entity_type_check` to take `object` (migration
0149 renamed things to objects).

**On the subject's page** the conversation is listed with its reason, worded
so it reads as your server's judgment and not as an observation, and a
Remove control. The page's record list cannot show these today: it renders a
ref only when its table has a `day_source` in the record type registry
(`entity_records_union` in `api/wiki.rs`), and the four session tables have
none, so the list skips them with a warning. Slice 4 adds a Conversations
section to subject pages that reads `about` links directly, which is simpler
than giving sessions a day source the day pipeline would then also read.

**Removing one** deletes the ref and records the pair in
`wiki_ref_removals`, so a later pass over the same conversation does not add
it back (decision 6).

**A re-cut or a deletion** that drops a conversation drops its links, the
same way it drops the title. `api::deletions` already deletes refs by source
and needs the session tables added.

**Readers.** About 60 queries outside tests read `wiki_refs`, and none reads
`resolved_by`. Most name a source table and a role (the day dossier joins
`data_communication_message` refs with roles sender and recipient), so they
never see an `about` link on a session. The ones that count every ref for a
subject do see them: the people, places and organizations lists rank by
`count(*)` over all refs (`api/wiki.rs`). Slice 4 checked each one against
decision 9. These now leave `about` out: the three list rankings, "Around
lately" in the chat's circumstances, the day writer's people and its
ranking in `day_memory`, an event's companions (`dayline/annotate.rs`), the
day's new subjects, an event's subject dots, search's tie-break and its
first-seen and last-seen counts, the article dossier's span, silence,
rhythm, co-subjects and days, the subject page's record feed, and the
project pass's evidence. These keep them: search's subject filter, the
wiki editor's fingerprint and the Conversations section. The model's SQL
catalog and the delete prompt say what `about` means.

### Step 5: articles marked due by what changed

- Accepting a note sets `update_requested_at` on that subject's article.
- A new ref, from code or from the model, moves only the article's evidence
  fingerprint. Requesting an update on every new ref would revise a frequent
  contact's article every hour. The 30-day rest stays for refs.
- The wiki editor stays switched off. Turning it on is the owner's call,
  because it spends money every hour. Until then this step changes nothing a
  person sees.

## Spoken requests stay a fast path

"Virtues, remind me to…", "note to self", "Virtues, what time is…" are you
talking to your server. They have to act within minutes, and they are the
only words allowed to act, because you said them to it. The current skill
keeps doing this on each transcript chunk, with its gate, its tools and its
limits, renamed `spoken-requests` (decisions 7 and 8). It was retired on
2026-12-14: a request said out loud now goes to the live voice agent.

Everything else said aloud reaches step 3 once the day pass has cut the day's
audio into conversations. That covers the "no phrase" suggestions the
semantic resolution plan assigns to conversation resolution.

## Not in this plan

- The thread-to-project and thing-to-object renames (slices 24 and 29 of
  [threads-plan.md](threads-plan.md)).
- The note writer and the `absorbed` exit
  ([wiki-notes-plan.md](wiki-notes-plan.md)).
- Merges and who is on the other end of an address
  ([identity-plan.md](identity-plan.md)), and a queue that asks about
  unclear cases, which is not designed (the plan for one is archived:
  [narrative-resolution-plan.md](../archive/narrative-resolution-plan.md)).
- Alias matching inside entity resolution. Step 4 reads aliases to find
  candidates; `people.rs` still matches handles only. Who a name means, and
  aliases with a scope, are in [name-resolution-plan.md](name-resolution-plan.md).

## Slices

1. **entity-resolution as a skill.** Built. The skill and its binary, the
   fingerprint in the skill's state, the loop and its spawn removed, the
   header corrected. `google-gmail-sync`, `plaid-transactions-sync` and
   `mac-ingest` reported no record count, so no `after` trigger could follow
   them; they now report what they wrote.
2. **session-cut as a skill.** Built. The skill and its binary, the cursors
   and retries in the skill's state, the loop and its spawn removed. Titling
   and the linked-conversation suggestion run in the same skill until slice
   3; its schedule can then slow to hourly, since it only closes
   conversations.
3. **One pass per conversation.** Built. The `semantic-resolution` skill
   and its program, `tasks` in the answer and offered through the
   suggestion gate, the re-read rule, the gate and its test, the spoken
   skill renamed with migration 0150. `semantic-resolution-written` removed,
   which closes its late-row gap; the project owner chose on 2026-12-01 to
   leave that gap until this slice. One privacy-boundary row. The manual
   line for what is sent.
4. **About links.** Built. Migration 0151 (the `reason` and `exchange_id`
   columns, `object`, `wiki_ref_removals`), the candidate finder and apply
   step in `sessionize/about.rs`, the Conversations section on the person,
   place, organization and object pages with the reason and Remove, a
   re-cut dropping links with their conversation, the reader check, and the
   rule changes in the four places decision 4 names. A read of two weeks of
   real conversations on a copy of the data, 2026-12-02, linked some message
   conversations to a second card for the person they were with: the sender
   lines carry that person's full name, and only the card in the
   conversation was left out. Candidates now also leave out any person with
   the same full name as someone in the conversation.
5. **Audio conversations in the pass.** Built. Step 3 reads each audio
   session with two or more voices (`speaker_mode`), so a conversation said
   aloud gets a title, links and suggestions like a written one. A session
   with one voice (a memo, something playing) is left out. The read is given
   the transcripts of the recordings inside the session, voices numbered,
   and told that which one is yours is not known. `Kind::Audio` joins the
   read (`Kind::READ`) but not `Kind::ALL`, because it has no source
   conversation and no conversation page: a subject's Conversations section
   opens it on its day's page, and the day's timeline shows its title.
6. **An accepted note marks the article due.** Built. `resolve_note` sets
   `update_requested_at` on the subject's article when a note is accepted,
   keeping an earlier request's time. A new ref still moves only the
   evidence fingerprint, which already counts every ref, `about` links
   included (`wiki_maintainer::evidence_fingerprint`). The wiki editor stays
   switched off, so nothing a person sees changes until the owner turns it
   on.
7. **An evaluation.** Built. Twenty invented conversations (twenty-two since
   slice 1 of [name-resolution-plan.md](name-resolution-plan.md)), each with the
   links a person would expect, scored for links made that should not be and
   links missed (`virtues-core/tests/fixtures/about_eval.json`,
   `summaries::about_eval`). Several are hard cases: a place named in
   passing, a common word that is a gym's alias, a person named only as who
   noticed something, an object named only as how to get somewhere, and
   chit-chat with no subject. A test that runs every time checks that code
   offers every expected subject as a candidate. The model run is an ignored
   test, because it spends money and needs a working Lite slot. Every
   fixture is invented (`.claude/rules/fixtures.md`). First run, 2026-12-02,
   on the Lite slot's default model through a local gateway: 18 links made,
   all expected, none that should not have been; 2 missed. c01 left out the
   car, which the conversation names only as "the car" and the candidate
   list names "Blue Volvo"; c05 left out the dentist, which is only the
   reason a run moved. Each object now goes to the read with the first line
   of the sentence you wrote about it ("Blue Volvo, an object: our car").
   The second run, the same day: 19 links made, all expected, 1 missed
   (c05).

Slices 1 and 2 change no behavior a person sees and can ship first.

## What each persona gets

- **Narrative seeker:** a person's or object's page lists the conversations
  about them, each with a line saying why, so an article has more to work
  from than who you messaged.
- **Quantified self:** counts of contact stay on what was observed. Links
  made from meaning can be counted on their own, and each one says why it
  exists.
- **Tech prosumer:** objects finally collect records, and every step of the
  chain shows in the skills list with its run log.
- **Recovery:** no counts, streaks or alarms. A filed link makes no
  notification and no Inbox item.
- **Data sovereign:** each conversation is sent to Lite once instead of
  twice, under one privacy-boundary row. Entity resolution and session-cut
  appear in the skills list and send nothing.
