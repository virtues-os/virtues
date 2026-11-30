# Spoken capture: things you say for your server to keep

**Status:** Proposed 2026-11-30. What counts as a capture and the seven
decisions under "Decisions" are the project owner's; the rest is proposed.
Nothing is built.

## What it is for

You are driving, walking or cooking, and you say "Virtues, remind me to renew
the parking permit on Friday" or "remind me to call the vet". The phone is
already recording. Your server should hear the request in the transcript and
put a task in your list, with the words you said beside it, without you
opening the app.

The rest of what the phone hears is used by suggestion only (see
[sessions-plan.md](sessions-plan.md), decision 8). A capture is different
because you asked for it, so it acts.

## Words

- **You** is the person whose server it is. **The project owner** makes
  product decisions for Virtues; their decisions are quoted.
- **Capture** is the code word for one request found in a transcript and what
  it made. No page uses the word; a task's card says "From what you said
  at 5:40 pm" (decision 2).
- **The Lite slot** is the cheapest model slot in the registry
  (`crates/virtues-registry/src/models.rs`). No model id appears in code.

## What counts as a capture

The project owner, 2026-11-30: "'virtues' mentioned not as a subject generally
'my virtues did xyz etc' but as a recipient by the user, or any 'remind me,
remind myself' therein too w out virtues."

So there are two kinds, and both act:

| Kind | Counts | Does not count |
|---|---|---|
| **Addressed.** You speak to your server by name. | "Virtues, remind me to renew the parking permit on Friday." "Add oat milk to the shopping list, Virtues." "Hey Virtues, note that the spare key is in the blue drawer." | "My Virtues wrote a good summary today." "I was telling Nick about Virtues." "Is Virtues still syncing?" A podcast or a video that says the word. |
| **Self-reminder.** You ask to be reminded or to have something noted, with or without the name: "remind me", "remind myself", "note to self", "don't let me forget", "make a note" (decision 1). | "Remind me to call the vet." "I need to remind myself to send the invoice tomorrow." "Note to self, the gate code changed." "Don't let me forget the charger." | "That reminds me of the trip." "She reminds me of my aunt." "I reminded myself yesterday." "Remind me, what time does it start?" asked of someone in the room for an answer now. |

A statement of intent with no request in it, such as "I have to stop putting
this off", is never a capture. Only an explicit request is.

A question is a capture only when it is addressed by name: "Virtues, how long
is the drive to the airport?" A question without the name is never one
(decision 5).

## What exists today

Read from the code on 2026-11-30.

- **The phone records five-minute chunks.** `chunkSeconds = 300` in
  `apps/web/plugins/audio/ios/Sources/Audio.swift`. A request said at the
  start of a chunk waits for the chunk to end, and a request can be cut in
  two at a chunk edge.
- **Transcription runs every two minutes.** `applets/transcription-resolution`
  drains untranscribed `data_audio_recording` rows on the Omni slot (flex
  tier, slower serving) and writes one `data_communication_transcription` row
  per recording. Speech from more than one voice is marked `[Speaker]:` with
  no numbers or names, and `speaker_count` is stored.
- **The Omni prompt already corrects spelling** for spoken tech words
  ("Claude", not "claw"). "Virtues" is not on that list, so it can come back
  as "virtue's" or "virtue".
- **Meeting tools write transcripts too** (Fathom, Fireflies, Granola), with
  speaker names. The Mac's call audio will reach the same table with your
  side on its own channel ([call-audio-plan.md](call-audio-plan.md)).
- **Tasks.** `app_tasks` has `title`, `notes`, `due_on`, `due_at`,
  `thread_id`, `source_url`, and `origin` limited to `owner`, `chat` and
  `assistant` (migration 0057).
- **Suggestions need a thread.** `app_suggestions.thread_id` is `NOT NULL`
  (migration 0116), so a capture with no thread cannot be a suggestion.
- **Time phrases.** The app reads "fri 9am" itself (`apps/web/src/lib/tasks/due.ts`);
  `virtues-core/src/server/api/tasks/time_phrase.rs` reads harder phrases on
  the standard slot and checks the answer is a real date, today or later.
- **Nothing reaches the phone.** APNs is not enabled
  ([reminders-plan.md](reminders-plan.md)), so your server cannot tell you a
  capture landed.

## How a capture is found

1. **Spelling.** Add "Virtues" to the Omni prompt's spelling rule, as the
   assistant's name. This is the only change to transcription. Detection runs
   after it, on text, so meeting-tool transcripts and call audio use the same
   path.
2. **A text filter, with no model.** Each new transcript row is matched,
   ignoring case, against the forms of the name ("virtues", "virtue's",
   "virtue,") and the self-reminder phrases. Most rows have no match and cost
   nothing more.
3. **A window around each match.** The sentence with the match and one on
   each side. A match in the first or last few seconds of a phone chunk also
   takes the end of the chunk before or the start of the chunk after. When
   that chunk has not been transcribed yet, the capture waits for it, up to
   ten minutes, and then goes ahead with what it has.
4. **One Lite call per transcript** with all its windows. For each window it
   returns:
   - `kind`: addressed, self-reminder, or none;
   - `request`: task, note, or question;
   - `title`: the request written as a task in your words ("Renew the
     parking permit");
   - `when`: the time phrase as spoken ("on Friday"), or empty;
   - `thread`: a thread name as spoken ("the lease thread"), or empty;
   - `quote`: the words you said, verbatim.
   The call is given your local time and nothing about your threads, tasks or
   people.
5. **Code checks and writes.**
   - `when` is read by the same path as a typed task date: the deterministic
     reader first, then the `time_phrase` call for what it cannot read. A
     phrase neither can read leaves the task with no date and the phrase in
     its notes.
   - `thread` is matched in code against your active threads' names. No match
     leaves the task without a thread.
   - The same request said twice in one transcript, or in two transcripts
     less than ten minutes apart, makes one task.
   - A re-transcribed recording makes nothing new: each capture has a key
     built from the recording and the quote.

## What a capture makes

- **A task**, for every task request. Its source is the transcript
  (`source_url = /record/communication_transcription/<id>`), and the card shows
  "From what you said at 5:40 pm" with the quote below it (decision 2).
  `origin` gains a value, `spoken`, so the task list can say where it came
  from and a bad run can be undone.
- **A note**, for every note request. It goes into the thread you name ("note
  for the house thread that…"), and otherwise into that day's notes on the
  day page (decision 3). Slice 2 checks where the day page's "Write a note"
  stores a note and writes there.
- **A chat with the answer**, for a question addressed by name. Your server
  answers it on the chat slot, as if you had typed it, and the chat waits for
  you with the question and the answer. Once your phone can get notifications
  from your server, a notification says the answer is ready (decision 5).

A wrong capture is removed in one tap, which dismisses the task, the note or
the chat, and the capture. Nothing else changes when one is removed: no
learning, no rule.

Once your phone can get notifications, each capture sends one quiet
notification, with no sound and no badge count: "Added: Renew the parking
permit" (decision 7).

## Storage

`app_captures`, one row per request found:

| Column | Meaning |
|---|---|
| `id` | |
| `key` | unique: the recording's stream id and the normalized quote |
| `transcription_id` | the row it was found in |
| `kind`, `request` | as returned, checked by code |
| `quote` | the words, verbatim |
| `task_id`, `chat_id`, `note_ref` | what it made: a task, a chat, or a note's route |
| `status` | `made`, `removed`, `waiting` (for the next chunk or a model), `failed` |
| `created_at`, `updated_at` | |

## Who spoke

Phone audio has no speaker names, so a passenger who says "Virtues, remind me
to…" or "remind me to…" makes a capture too. The Lite call sees the
`[Speaker]:` marks and returns none when the request is plainly made to you
by someone else ("Can you remind me to bring the charger?"). Anything else
makes the task, and one tap removes it (decision 4). Missing your own request
costs more than an extra task.

Meeting-tool transcripts name speakers, so code keeps only your lines. The
Mac's call audio labels your channel, which gives the same answer.

## Latency

A request reaches your list after the rest of its five-minute chunk, the
phone's upload, the next two-minute transcription tick and the flex tier's
wait. Slice 1 measures this on a phone and the manual states what was
measured. Rotating the chunk early when the name is heard would need
on-device word spotting, which is out of scope.

Nothing is captured while the mic is muted by the schedule, a muted place or
the Control Center pause, because nothing is recorded.

## Without a model

With no Lite slot, a spending limit reached or a failed call, the capture
stays `waiting` and the call is tried again later. A pattern match never
makes a task by itself.

## Deleting

Deleting a transcript through `api::deletions` deletes its captures. A task
it made stays in your list, because it is now yours, and loses its quote and
its source link (decision 6). A note and a chat it made stay for the same
reason and lose their link to the recording.

## What leaves the server

The transcript already left as audio to the Omni slot's provider. Captures
send the matched windows' text and your local time to the Lite slot's
provider, and a hard time phrase to the standard slot's. A question goes to
the chat slot's provider as any chat message does. Slice 1 adds a row
to [privacy-boundary.md](../build/privacy-boundary.md) and a line to the
manual. Nothing on a page marks it.

## What each persona gets

- **Narrative seeker:** a thought said aloud keeps your own words beside the
  task, with the time you said it.
- **Quantified self:** nothing changes by default. Tasks gain a source that
  opens the transcript.
- **Tech prosumer:** speaking to your server from the car and finding the
  task waiting is the feature people show others.
- **Recovery:** only an explicit request becomes a task. No counts, no "you
  said you would", no overdue marks, and a removed capture never comes back.
- **Data sovereign:** the filter runs on the server; the manual says what the
  Lite call sends.

## Slices

1. **Tasks from phone transcripts.** The spelling rule, the filter, windows
   with the chunk-edge wait, the Lite call, the time path, thread names,
   repeats, `app_captures` and `origin = 'spoken'` (one migration), the
   quote on the task card, one-tap removal, deletion, the privacy row. An
   invented set of utterances in the repo, positive and negative, scored for
   both missed and wrong captures before it ships. Latency measured on a
   phone.
2. **Notes**, into the named thread or the day's notes.
3. **Questions addressed by name**, answered in a chat that waits for you.
4. **Meeting-tool transcripts and call audio**, keeping only your lines.
5. **Notifications**, once APNs sends: one quiet notification per capture,
   and one when a question's answer is ready.

## Decisions

The project owner's choices, 2026-11-30, from options with examples. Where
the owner typed an answer it is quoted.

1. **More phrases.** "Note to self", "don't let me forget" and "make a note"
   count the same as "remind me". Chose "Yes, add all three".
2. **The words on the card.** "From what you said at 5:40 pm", with the
   quote below it.
3. **Where a note goes.** The thread you name, otherwise that day's notes on
   the day page ([day-article-plan.md](day-article-plan.md), "Write a note").
4. **Other voices.** Make the task when someone else may have said it; one
   tap removes it.
5. **Questions.** "open a chat with the answer and give a phone notification
   for when its ready. ONLY if 'virtues, question' is the design, otherwise
   this coudl get out of hand." Only a question addressed by name is a
   capture.
6. **A deleted recording.** The task it made stays and loses its quote and
   link.
7. **Confirmation.** One quiet notification per capture once the phone can
   get notifications, with no sound and no badge count.

## Traps

- A request cut by a chunk edge reads as two fragments. Read across the edge
  before deciding.
- The name is also an ordinary English word. "Virtue" alone, as in "by
  virtue of", is not the name; the filter matches it only next to a comma or
  at the start or end of a sentence, and the Lite call decides.
- Background media says "remind me" too. The Omni prompt tells the model not
  to write media as the wearer's speech and to list `background_media` in the
  scene. When the scene lists it, the Lite call is told so.
- A re-transcribed recording must not make the task twice. Key on the
  recording and the quote.
- Examples, fixtures and tests use invented speech only
  (`.claude/rules/fixtures.md`). Never quote a real transcript.
