# Spoken capture: things you say for your server to keep

**Status:** Proposed 2026-11-30, rewritten the same day as a skill. What
counts as a capture and the thirty-two decisions under "Decisions" are the
project owner's; the rest is proposed. Slices 1, 3, 4, 5 and 7 and the first part of
slice 6 are built on wave and have not run on a server, and so is the server half of slice 2 (`POST /api/said`,
`virtues-core/src/api/said.rs`). The phone half of slice 2 is not built: it
needs a build on a device, and the four checks under "The door you open" come
first. Slice 5 is the server's waits ("Step 1 in detail"). Slice 1 is: the skill, the runner rule, `create_task`'s source, deletion, the
task page line, the spelling rule and the privacy row. Left before it ships:
the invented utterance set and its score, latency on a phone, the manual line,
and the name you gave your assistant.

## What it is for

You are driving, walking or cooking, and you say "Virtues, remind me to renew
the parking permit on Friday" or "remind me to call the vet". The phone is
already recording. Your server should hear the request in the transcript and
put a task in your list, with the words you said beside it, without you
opening the app.

The rest of what the phone hears is used by suggestion only (see
[sessions-plan.md](sessions-plan.md), decision 8). A capture is different
because you asked for it, so it acts.

## What this plan covers

The project owner chose to keep these in one plan (2026-11-30):

1. **Requests through the always-on mic**: "Virtues, …" and "remind me",
   made into tasks, notes and answers.
2. **The door you open**: Siri, the Action Button and Shortcuts, as a chat
   message by voice.
3. **Speed**: the server's waits, then the name heard on the phone.
4. **Suggestions from what was said with no request**, in the Inbox and on
   the day page. This part applies to every kind of conversation, messages
   and email included, and is built with conversation resolution in
   [sessions-plan.md](sessions-plan.md).
5. **Skills that listen**, and your own rules.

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
- **Transcription runs every two minutes.** `skills/transcription-resolution`
  drains untranscribed `data_audio_recording` rows on the Omni slot (flex
  tier, slower serving) and writes one `data_communication_transcription` row
  per recording, with `ON CONFLICT (source_stream_id) DO NOTHING`. Speech from
  more than one voice is marked `[Speaker]:` with no numbers or names.
- **The Omni prompt already corrects spelling** for spoken tech words
  ("Claude", not "claw"). "Virtues" was not on that list.
- **Skills can start on new rows.** `trigger: new <table>`
  (`scheduler/watch.rs`) starts a run when rows land in a data table. Each
  row goes to one run, and the gate and the prompt read the batch as
  `new_rows`. No shipped skill used a data trigger before this one.
- **A gate is read-only SQL in the skill file.** No rows means no model call
  (`skill_runner/run_sql.rs`). Its rows reach the prompt as a table, with
  times in your zone.
- **`create_task` exists.** It takes a title, a day or a day and time the
  model writes (`2026-12-04T17:00`), a home such as a thread, and notes, and
  records the task as made by the run (migration 0122). Its source was always
  the chat it came from.
- **A task already shows where it came from.** `TaskSource.svelte` draws the
  source record with its time under "Where it came from".
- **Deleting a record** goes through `api::deletions`, which also takes the
  record's quoted lines out of suggestions (`forget_quotes`). Tasks were not
  covered.
- **Meeting tools write transcripts too** (Fathom, Fireflies, Granola), with
  speaker names. The Mac's call audio will reach the same table with your
  side on its own channel ([call-audio-plan.md](call-audio-plan.md)).
- **CarPlay pauses the mic.** The app releases its audio session while a
  car's audio is the route (`pausePorts = [.carAudio]` in `Audio.swift`), so
  the car keeps its sound. In a CarPlay car the always-on mic hears nothing,
  and the door you open is the only way in.
- **"Hey Siri" is off while the app records.** iOS stops listening for it
  while another app has the mic, and the Device screen says so: "“Hey Siri”
  is off while recording. Hold the side button instead."
  (`MobileDeviceScreen.svelte`). Siri by the side button still works, and it
  interrupts the recording, which starts again afterwards (`Audio.swift`).
- **The app already has App Intents and an App Group.** The Control Center
  recording switch is one (`gen/apple/VirtuesControls/RecordingControl.swift`).
  The share sheet writes into the App Group and the app sends it on the same
  outbox road as audio, because the connection to your server lives in the
  app's own process and an extension cannot reach it
  ([record/bookmarks.md](../record/bookmarks.md)).
- **A chat turn runs on the server in its own task** (`spawn_turn_driver` in
  `api/chat.rs`) and finishes whether or not an app is watching.
- **Nothing reaches the phone.** APNs is not enabled
  ([reminders-plan.md](reminders-plan.md)), so your server cannot tell you a
  capture landed.

## How it is built: one skill

Spoken capture is a skill, `skills/spoken-capture/SKILL.md`. The rules about
what counts live in its prompt, in prose; the filter lives in its gate, in SQL.
Code keeps only what must hold every time, inside the tools.

| Part | Where | What it does |
|---|---|---|
| Trigger | `trigger: new data_communication_transcription` | wakes on each new transcript |
| Gate | SQL in the file | keeps phone transcripts whose text, or the end of the transcript before, has the name or a reminder phrase; adds the end of the transcript before; no rows means no model call |
| Prompt | the body, on the Lite slot | decides which matches are requests, writes each as a task, finds a named thread with `sql_query`, skips a request already made in the last hour |
| Tools | `sql_query`, `create_task` | `create_task` takes the transcript as the task's source and the quote as its notes |

### The gate

It reads `new_rows` and returns, for each matching transcript, its id, when it
started, its text, how many voices it heard, its sounds, and the last 400
characters of the phone transcript before it when that started less than ten
minutes earlier. The pattern, ignoring case: the name ("virtue", "virtues",
"virtue's") or "remind me", "remind myself", "note to self", "make a note",
"don't let me forget". "By virtue of" wakes it too; the prompt decides.

A gate that reads `new_rows` decides what the prompt sees. The runner hands
the prompt the gate's rows and not every new row, so transcripts with no
match never reach the model.

### Chunk edges

A request said across two recordings reads as two fragments. The prompt is
told to leave a request that runs off the end of a transcript, and to finish
one that starts in the end of the transcript before. Each run reads its own
transcript and the end of the one before, so no state waits between runs.

### What the prompt is told

Your rule and the examples in "What counts as a capture", all invented. For
each request: write the title as a short task in your words, the day or time
you said as a date in your zone, the thread you named if one matches an active
thread, the quote in the notes, and the transcript as the source. A request
said by someone else to you ("Can you remind me to…") is not yours. The same
request already made as a task in the last hour is skipped.

## What a capture makes

- **A task**, for every task request. Its source is the transcript
  (`source_url = /record/communication_transcription/<id>`), its notes hold
  the quote, and "Where it came from" reads "From what you said at 5:40 pm"
  above the transcript (decision 2). The run's record lists it as made.
- **A note**, for every note request. It goes into that day's notes on the
  day page, the ones "Write a note" writes (`wiki_notes` on the day), as your
  note in your words, naming the recording it was said in (`add_note`,
  `tools/notes.rs`). The day is the one you said it on, in your zone.
  A note for a thread you name goes on a page called Notes in that thread's
  folder (decision 32), one dated line per note with a link to the recording:
  "Jan 3, 2030: The boiler was serviced." The page is found by its name among
  the thread's pages and made on the thread's first note. A page you renamed
  is yours, and the next note makes a new Notes page. A thread note is not
  also written to the day's notes.
- **A chat with the answer**, for a question addressed by name. The question
  is written into that day's chat as your message (`answer_in_chat`,
  `tools/answers.rs`), the same chat the door you open uses, and the
  `spoken-answer` skill answers it there on the Standard slot. Its file lists
  three tools, and all three only read: `think`, `sql_query` and
  `semantic_search`. A test holds it to those. The capture run does not wait
  for the answer; it is written when the answering run ends, one answer at a
  time. When no answer can be written, the chat says so: "Your server could
  not answer this. Ask it again here." Those words are open. Once your phone
  can get notifications from your server, a notification says the answer is
  ready (decision 5).

A wrong task is removed in one tap, like any task. After a few removals of
the same kind, your server asks once whether to change the rule, such as
"Stop adding tasks from other voices?" Saying yes edits your copy of the
rules, which you can read and undo. It never changes them without asking
(decision 31).

Once your phone can get notifications, each capture sends one quiet
notification, with no sound and no badge count: "Added: Renew the parking
permit" (decision 7).

## Storage

No new table. The task holds its source and its quote, and the run's record
holds which tasks it made. A transcript reaches one run, so a re-transcribed
recording, which writes no new row, makes nothing twice.

## Who spoke

Phone audio has no speaker names, so a passenger who says "Virtues, remind me
to…" or "remind me to…" makes a task too. The prompt sees the `[Speaker]:`
marks and skips a request plainly made to you by someone else ("Can you
remind me to bring the charger?"). Anything else makes the task, and one tap
removes it (decision 4). Missing your own request costs more than an extra
task.

Meeting-tool transcripts name speakers, so slice 9 keeps only your lines. The
Mac's call audio labels your channel, which gives the same answer.

## Latency

A request reaches your list after the rest of its five-minute chunk, the
phone's upload, the next two-minute transcription tick, the flex tier's wait,
and the data trigger's settle minute and one-minute poll ("Speed: what the
spike found" adds these up). Slice 1 measures this on a phone and
the manual states what was measured. Slice 5 removes the server's share of
the wait, and slice 11 cuts the recording early when the name is heard.

Nothing is captured while the mic is muted by the schedule, a muted place or
the Control Center pause, because nothing is recorded.

## Without a model

A pattern match never makes a task by itself. With no Lite slot, a spending
limit reached or a failed call, the run fails and shows on the skill's page.

As built, a data trigger hands a row to one run, so a transcript whose run
failed is not read again and its request is lost without a sign. That is the
largest hole in slice 1. Slice 5 closes it: a run that fails or stops on its
limit gives its rows back, and they are tried again with the next rows, up to
a few times. Until then the day page's line for requests your server was not
sure about is the only trace.

## Deleting

Deleting a transcript through `api::deletions` takes it out of every task
that names it as a source: the source link goes, and so do the notes when the
assistant wrote them and nobody has edited them since (decision 6). The task
stays in your list. This holds for a task made from any record.

## What leaves the server

The transcript already left as audio to the Omni slot's provider. A capture
run sends the matching transcripts' text, the end of the transcript before,
your local time and the names of your active threads when it looks one up, to
the Lite slot's provider. A question goes to the chat slot's provider as any
chat message does. Slice 1 adds a row to
[privacy-boundary.md](../build/privacy-boundary.md) and a line to the manual.
Nothing on a page marks it.

## What each persona gets

- **Narrative seeker:** a thought said aloud keeps your own words beside the
  task, with the time you said it.
- **Quantified self:** nothing changes by default. Tasks gain a source that
  opens the transcript.
- **Tech prosumer:** speaking to your server from the car and finding the
  task waiting is the feature people show others.
- **Recovery:** only an explicit request becomes a task. No counts, no "you
  said you would", no overdue marks, and a removed task never comes back.
- **Data sovereign:** the filter runs on the server as SQL you can read in
  the skill file, and the manual says what the Lite call sends.

For the later parts:

- **Narrative seeker:** the day page shows what you asked for and what was
  said that mattered, in your words, beside the conversation it came from.
- **Quantified self:** saying "log two glasses of water" feeds a site they
  built, so their own numbers grow without typing.
- **Tech prosumer:** the Action Button and Siri door, and the tone when the
  name is heard.
- **Recovery:** suggestions state what was said and never count, rank or
  repeat. "Something another person promised you" is one suggestion. It does
  not keep watch on that person. And "something you said you would do" never comes
  back after you set it aside. No suggestion names a slip or a streak.
- **Data sovereign:** Siri's dictation is Apple's, and the manual says so
  beside the door.

## Which name it listens for

Settings lets you rename your assistant. The mic listens for the name you
gave it and for "Virtues" (decision 24). The gate reads the name from
`app_assistant_profile.assistant_name`, which is "Virtues" until you change
it, and the transcription prompt is given it so it is spelled
the way you spell it. Slice 1 as built knows only "Virtues".

## On by default

Listening is on for everyone who records audio, and the Device screen's Audio
card says so in one line (decision 25). The skill can be turned off on its
page, and it is capped at $0.50 a day. The line's words are open.

## Two doors

The phone's mic cannot tell who is speaking, so what a spoken request may do
depends on which door it came through (decisions 8 and 12).

| Door | Who it could be | What it may do |
|---|---|---|
| **The always-on mic.** Anything the phone hears. | anyone near the phone | Add things one tap removes: a task, a note, an entry in a skill that listens, a chat that answers a question. It never edits, finishes, deletes or sends. |
| **The door you open.** Siri, the Action Button or Shortcuts, in a car through CarPlay. | whoever holds the phone or speaks to Siri | A chat message by voice, locked or not (decision 20): anything you could type, with chat's tools and chat's own approvals. It is sent at once, with no five-minute wait. |

Through either door, nothing you say reaches another person without a tap. "Virtues,
tell Nick I'm running ten minutes late" writes a draft that waits for you
(decision 9).

The second door works on a locked phone, so Siri's own voice match is what
stands between a passenger and a chat turn. Chat's approvals cover sending
and deleting: nothing is sent to anyone and nothing is deleted without a tap
on the phone. They do not cover changes to your own lists. `create_task` and
`update_task` ask nobody, so someone who reaches Siri on your locked phone can
add, change or finish your tasks. That follows from decision 20, and a task's
history shows each change.

A question through the always-on mic is answered with tools that only read.
The run that answers it (`skills/spoken-answer`) may not add, change or
finish anything, which keeps the first door to its rule.

Two limits follow from the names. Siri opens the door by the app's name, so
the door is "Virtues" whatever you called your assistant. A wake-word model
is trained for one word, so slice 11 hears "Virtues" and not a name you
chose; a name you chose still works through the ordinary five-minute path.

## The door you open

You press the Action Button or call Siri, say "Virtues", and then say what
you want. Siri hands the app text, so there is no recording, no transcription and
no five-minute wait.

**When each way works.** The two doors cover for each other:

| Where you are | Hands-free | With a press |
|---|---|---|
| Recording, not in a CarPlay car | The always-on mic: say "Virtues, …" and it is heard with everything else, minutes later. "Hey Siri" is off. | The Action Button, or the side button for Siri, then say it. Instant. |
| In a CarPlay car | The app has let go of the mic, so "Hey Siri" should work again, as does the wheel's voice button. The always-on mic hears nothing. | The same buttons. |
| Recording off | "Hey Siri". | The same buttons. |

Whether "Hey Siri" comes back the moment the app lets go of the mic in a
car is not verified, and it is on the list of checks.

**What you say.** Any phrase with the name opens the one door: "Virtues",
"tell Virtues", "ask Virtues", "hey Virtues" (decision 23). Siri then asks for
the rest and you say it. Your server works out whether it is a task, a note, a
question or anything else you could type. The bare name may only open the
app; the first thing the build checks is which phrases Siri accepts.

**Where it lands.** Everything you say on one day is one chat, "Said on
Tuesday", linked from that day's page (decision 21). A later request can
refer to an earlier one. What your server did shows in the chat as it would
for a typed message: the task it added, the draft that waits for your tap.

**What Siri says back** (decision 22). What it did, in one line: "Added: Call
the vet." A question's answer is not read aloud: "The answer is in Virtues."
When your server does not answer within a few seconds, or cannot be reached:
"Saved. Virtues will get it."

**The server half, built.** `POST /api/said` takes `{text, id, said_at,
wait_seconds}` from a paired device (`api/said.rs`).

- The request becomes your message in the day's chat, and the turn starts
  through the same function a typed message uses (`chat_handler`), so it has
  chat's tools, limits and approvals, and chat's own refusals come back as
  they are (no model set up, a spending limit).
- The day's chat is made on the day's first request, named "Said on
  Thursday", and chat titling leaves the name. The day is the one the request
  was said on, in your zone, so a request the phone held overnight lands in
  yesterday's chat.
- The reply waits for the turn, eight seconds unless the phone asks for
  another time, twenty-five at most, and carries one line: "Added: Call the
  vet.", "Added 2 tasks.", "Marked done: Call the vet.", "Changed: Call the
  vet.", or "The answer is in Virtues." for anything else. The line is built
  from the tasks the turn made or changed, never from the reply's words. The
  wording of every line but the first and the last is open.
- A request carries the phone's id for it. One sent twice starts one turn.
- A second request while the first is still running waits for it, up to
  twenty seconds.
- Nobody watches this turn, so it may run five minutes, the cap for an
  unwatched turn (`live_turn::UNATTENDED_CAP`).

**The phone half, not built.** What the app's code allows, read 2026-11-30:

- Every App Intent today lives in the Control Center extension
  (`VirtuesControls`), a separate process that cannot reach your server. The
  app target itself has no Swift file, only `Sources/virtues/main.mm`, so the
  intent is the app's first, and adding it means adding the file to the
  Xcode project by hand; the project is never regenerated.
- Inside the app's process the web view reaches your server through a
  loopback address the app serves (`virtues-reach-client`, `proxy.rs`). The
  intent can post to `/api/said` there with no new bridge into Rust.
- When that post fails, the request goes onto the outbox the share sheet and
  audio use (`virtues_enqueue`), under a stream of its own, and the uploader
  posts it to `/api/said` with its `id` and `said_at` when the phone next
  reaches your server.
- Siri then says the reply's line, or "Saved. Virtues will get it."
- *What leaves.* Siri's dictation is Apple's. The text then goes to the chat
  slot's provider as any chat message does.

**To check before building:** which phrases Siri accepts with the name alone;
whether iOS starts the app's Rust side when the intent runs while the app is
not running; how long an intent may wait for the server; the same through
CarPlay with the phone locked; whether "Hey Siri" works in a CarPlay car
while recording is paused; and that a Siri request while recording brings the
recording back afterwards, as a side-button Siri does today.

## Skills that listen

A skill or a site you made can take spoken requests (decision 11). "Virtues,
log two glasses of water" runs your water log; "Virtues, add forty dollars for
gas to the trip budget" runs the budget.

The assistant matches the request to the skill (decision 27). A skill writes
no phrases. When a request addressed by name is not a task, a note or a
question, the listening skill asks for the skills that can take one
(`tell_skill`, `tools/heard.rs`): the ones you made, or had the assistant
make, that are on and have a prompt. It sees each one's name and description,
and starts the one that plainly fits with your words as its message. "Log
water", "I drank two glasses" and "add water" all reach the same skill. When
none fits, nothing runs.

A run started this way may only add, which keeps to the first door's rule.
Whatever the skill's file lists, the run is offered the tools that read and
the one that writes its own tables, and that tool takes an INSERT alone: no
UPDATE, no DELETE, no `ON CONFLICT … DO UPDATE`. A skill that needs more to
do its job says so in its run and does nothing. The run's history shows the
words it was given.

Not built: showing a request that fit no skill on the day page.

## What you say with no phrase

Speech with no request in it never makes anything by itself. It becomes a
suggestion with the line that was said, and one tap acts on it (decision 10).
The project owner chose every kind offered, and added two (decision 26):

| Kind | Example, invented | The suggestion |
|---|---|---|
| Something you said you would do | "I'll send it Friday." | Add a task for you. |
| Something another person asked of you | Nick: "Can you send me that invoice?" You: "Sure." | Add a task for you, with Nick's line. |
| Something another person promised you | "I'll get you the quote by Monday." | Add a follow-up, so you notice if it never comes. |
| Something you finished | "I called the vet this morning." | Mark your open task "Call the vet" done. |
| A change to your calendar | "Let's move dinner to six." | Move Thursday's dinner from 7 pm to 6 pm. |
| Something for the assistant to do | "I'll send you a link to book a time." | Start the assistant with a prompt: find a time for you and Nick this week and draft the message with the link. |

**One tap does it** (decision 28). Your tap is the approval. A change to
your own calendar or lists happens at once, and the suggestion shows what
changed, with undo. Anything that reaches another person, such as an invite
or a message, stops as a draft for a second tap (decision 9). A calendar
change needs write access to the calendar
([google-write-access-plan.md](google-write-access-plan.md)).

**Where you see it** (decision 29). In the Inbox's Triage section with the
other suggestions, and on the day page beside the conversation it came from.
Acting on it in one place clears it in both.

This is conversation resolution's job, for every kind of conversation
([sessions-plan.md](sessions-plan.md), decision 8). A conversation's summary
already files it into an Automatic thread or suggests the filing
(`sessionize/summaries.rs`). A suggestion may now belong to no thread. Still
missing: the call that reads a conversation for these six kinds, and the
kinds beyond `task`, `file` and `archive`: mark done, a calendar change, and
a prompt for the assistant.

## How the work splits into skills

One skill per job, across sources (decision 16):

| Skill | Job | Today |
|---|---|---|
| `transcription-resolution` | audio to text | a program on the Omni slot |
| `spoken-capture` | requests you make out loud | this plan |
| conversation resolution | title, summary, headings, links, thread filing and suggestions for every conversation, whatever the source | core code for message conversations (`sessionize/summaries.rs`); a skill later |
| people and places | who and where a record is about | core code, by rules (`entity_resolution/`) |

Cutting conversations, ids and entity matching stay in code, because they
must give the same answer every time.

## Where a task goes when you name no thread

"Remind me to call the vet", and you have a thread called Dog. When Dog is set
to Adding: Automatic, your server files the task there and says why. Otherwise
the task stays unfiled with one tap to file it (decision 14). This is the rule
conversations follow. Adding: Automatic is hidden today
([thread-agent-plan.md](thread-agent-plan.md), decision 10), so this arrives
with it.

## What "remind me" means

A task. With no time said, it has no date. With a time said ("remind me at
nine tomorrow"), the task is planned for then, and once your phone can get
notifications it tells you at that time (decision 18).

## The day page says what it heard

Until notifications exist, the day's page is the receipt (decision 15): a line
for each thing added from what you said, each opening its recording, and a
line for each request your server was not sure about ("heard something like a
request at 5:40 pm") with one tap to add it. The unsure ones are thread-less
suggestions, which exist now and show in the Inbox. The day page does not
draw them, or the things added from what you said, yet.

## Looking back

When a listening skill is new or its prompt changes, it offers once to read
the last seven days. What it finds comes as suggestions, never as tasks added
by itself, because an old request may already be done (decision 17). A data
trigger only reads rows from now on, so looking back is a separate run.

## Your own rules

You change what a listening skill counts by telling the assistant: "also
treat 'jot this down' as a note", "never make tasks from calls with my
lawyer". The assistant edits your copy of the skill's prompt, shows the
change, and you can undo it; the shipped prompt stays underneath
(decision 19). A shipped skill's override file may already change its prompt
(`skill_templates/skill.rs`).

## Speed: what the spike found

The project owner, 2026-11-30: "spike if seconds is possible, i know our
payloads from ios to server are 5 min intervals, but if 'virtues' is heard
maybe we can expediate that?"

Done 2026-11-30 by reading the code and the numbers already measured. No
timed run was made, so the two figures marked "estimate" need a real run.

**The answer.** About ten to fifteen seconds after you stop speaking is
reachable, with a tone the moment the name is heard. One or two seconds is
not, because a model call sits in the path. Without any phone work, the
typical wait can drop from about five and a half minutes to about three.

### Where the time goes today

| Wait | How long | From |
|---|---|---|
| The rest of the five-minute recording | 0 to 300 s | `chunkSeconds` in `Audio.swift` |
| Encode, enqueue, upload | a few seconds; the enqueue nudges the upload, and a parked connection has to dial first | `reach/src/ffi.rs`, not timed |
| The transcription tick | 0 to 120 s | `cron 0 */2 * * * *` |
| A backlog ahead of it | none usually; the queue is oldest first, ten a run, so after hours offline a new recording waits its turn | `transform.rs` |
| Transcribing a five-minute recording on the flex tier | 17 s median (10 s on standard) | [transcription-bakeoff-2026-11.md](../record/transcription-bakeoff-2026-11.md) |
| The data trigger's settle time | 60 s, always | `SETTLE` in `scheduler/watch.rs` |
| The data trigger's poll | 0 to 60 s | once a minute |
| The capture run on the Lite slot | a few seconds | estimate |

Added up: about a minute and a half at best, about five and a half minutes
typically, about ten at worst.

### Three steps, cheapest first

1. **Take the waits out of the server.** No phone work. Transcription starts
   when a recording arrives, without waiting for the tick. The capture skill starts when
   the transcript is written: a run that wrote rows starts the skills waiting
   on that table, without the settle minute, which exists for rows written by
   long transactions from outside. Typical wait falls to the rest of the
   recording plus about half a minute. Every skill downstream of a transcript
   gets the same gain.
2. **Hear the name on the phone and cut early.** The app already has the
   audio in hand as 16 kHz mono in its tap (`process()`), and cutting a
   recording is one call (`rotate(restart: true)`). A small word spotter runs
   on that audio for the name only. On a hit the phone plays a tone, waits
   for about a second and a half of quiet, cuts the recording there, and
   marks it urgent. The cut recording is the ordinary recording, ended early,
   so the request is heard once and nothing is made twice. The server puts an
   urgent recording at the front of the transcription queue and on the
   standard tier. After you stop speaking: the quiet wait, one to three
   seconds to upload, two to four to transcribe a short recording
   (estimate), and the capture run.
3. **Tell you it landed.** Through Push, once it is turned on for the app
   (decision 30). Answering over the app's live connection while it records
   was set aside: it goes silent when the app is not running, and it would be
   a second mechanism to keep.

### Step 1 in detail: the server's waits

Planned in on 2026-11-30 (the project owner: "Yes, plan it in"). No phone
work, and nothing a person sees changes except how soon things appear.

**What the code does today.** Read 2026-11-30.

- A webhook from the phone starts `ios-ingest` through the runner
  (`server/webhook.rs`), and the run ends with a count of records.
- `transcription-resolution` starts on its two-minute cron and drains
  recordings with no transcript, oldest first, ten a run.
- `data_audio_recording` is not in the registry, so no skill can say
  `trigger: new data_audio_recording`.
- A data trigger takes rows only up to a minute ago (`SETTLE`), because a
  row's `created_at` is when its transaction began and it may commit some
  seconds later. The scheduler polls once a minute.
- A skill runs one at a time. A start that finds it running is skipped.

**Four changes.**

1. **A skill can start after another skill.** A new trigger form,
   `after <skill>`: when a run of that skill ends in success with at least
   one record, the skills that name it start. `transcription-resolution`
   gets `after ios-ingest` beside its cron, and a gate that returns a row
   only when a recording has no transcript, so an ingest of steps or heart
   rate starts nothing. The cron stays for retries. `after mac-ingest` joins
   it when the Mac's call audio writes recordings.
2. **A data trigger can take rows as soon as they are written.** When any
   run ends with at least one record, the scheduler polls the data triggers
   at once, and that poll takes rows up to now. The ids it takes are
   remembered (`app_skill_taken`) until the once-a-minute poll has passed
   them. That poll keeps its settle minute and leaves out the remembered
   ids, so a row that committed late is still taken and no row is handed to
   a skill twice.
3. **A start that was skipped is not lost.** A start that finds the skill
   running is remembered, and the skill starts again when that run ends.
   Without this, a recording that arrives while a transcription run is going
   waits for the next cron tick.

4. **A failed run gives its rows back.** A data trigger's rows go to one
   run today, so a run that fails or stops on its spending limit loses them.
   The rows a failed run took are offered again with the next ones, up to
   three times, and after that the run's page says which rows it gave up on.

Recordings from the last fifteen minutes are transcribed before a backlog,
so a phone that was offline for hours does not put what you just said behind
everything it missed.

**What it gives.** A request reaches your list after the rest of its
recording and about half a minute: the upload, about 17 s of transcription on
the flex tier, and the capture run. Best case about half a minute, typical
about three minutes, worst about five and a half. Every skill that waits on
another gets the same gain, such as a skill that waits on new transcripts or
new messages.

**What it cost.** One migration (`app_skill_taken`, and `after` among the
triggers a run row may name), one trigger form in the skill reader with its
lines in `skills/AUTHORING.md` and `agents/plan/applet-shape.md`, and the
runner calling the scheduler when a run ends (`run_ended` in
`skill_runner/mod.rs`). A skipped `after` start is remembered in memory, so
a restart forgets it and the skill's own schedule picks the work up. A run
started this way shows in run history as "After another skill"; those words
are open. `ios-ingest` runs many times an hour, so the transcription gate
runs that often; it is one indexed query.

**Tests.** A run that ends with records starts the skill that names it, and
one that ends with none does not. A row taken early is not in the next
settled poll, and a row that commits after the early poll is. A start
skipped for a running skill fires when the run ends. With invented rows
only.

### The word spotter

Two ways to hear the name, and one recommendation:

- **A small wake-word model** (recommended). The kind that runs on a
  Raspberry Pi: a few megabytes, trained on synthetic speech of the one
  word. It can run in the app's Rust side or as Core ML. It needs a model
  trained for "Virtues".
- **Apple's on-device speech recognizer.** No training, but it is built for
  short sessions, and running it all day costs far more battery.

A false wake costs one early cut and one short transcription, and the
server still decides whether anything was asked. "Virtuous" and "virtual"
will wake it sometimes.

### What only a phone can answer

- Battery over a full day with the spotter on.
- False wakes a day, and misses in road noise.
- Whether the tone can play while recording without the recording hearing
  it as speech.
- How long the upload takes when the connection was parked.

### What was set aside

- **Shorter recordings for everyone**, such as one minute. It gets to about
  a minute with no model on the phone, at five times the uploads, dials and
  transcription calls all day.
- **Turning speech into text on the phone.** It saves the two to four
  seconds of transcription, and then the same words also arrive in the
  ordinary recording, so the request would be heard twice.
- **Spotting "remind me" on the phone.** One name is a small model; a set of
  phrases in any sentence is speech recognition. Those stay on the ordinary
  path, which step 1 makes faster.

## Slices

1. **Tasks from phone transcripts.** Still to add after the first build: the
   name you gave your assistant in the gate and the transcription prompt, and
   the line on the Audio card. Built: the skill (trigger, gate, prompt), the
   runner handing the prompt only a gate's rows when the gate reads
   `new_rows`, `create_task` taking a record as its source, deletion clearing
   task sources, "From what you said" in "Where it came from", the spelling
   rule, the privacy row. Before it ships: an invented set of utterances,
   positive and negative, scored for missed and wrong tasks, and latency
   measured on a phone.
2. **The door you open.** Server half built: `POST /api/said`, a chat per
   day, the one-line reply, one turn for a request sent twice. Phone half
   not built: one App Intent in the app, any phrase with the name, the
   outbox fallback, after the four checks on a device. In a CarPlay car this
   is the only way in, so it comes before the rest.
3. **Notes.** Built: `add_note` writes into the day's notes, or onto the
   Notes page in the folder of a thread you name, and the skill keeps a note
   when you ask for one.
4. **Questions addressed by name** through the mic. Built: the question is
   written into that day's chat and the `spoken-answer` skill, which can only
   read, answers it there. The answer is a skill's run written into the chat,
   and not a chat turn, so it shows as plain text with its citations as
   written.
5. **The server's waits.** `after <skill>`, the early take with its
   remembered ids, the remembered start, rows given back by a failed run, and
   recent recordings first. No phone work.
6. **Suggestions with no thread.** Built: a task suggestion may be about no
   thread (migration 0139, `api/suggestions.rs`), the Inbox lists it with the
   others, and the listening skill offers a task it is unsure you asked for
   (`suggest_task`, `tools/heard.rs`): "Heard something like a request at
   5:40 pm: Bring the charger", resting on the recording, one tap to add,
   five a day at most, gone after a week. Not built: the lines on the day
   page, the kinds that mark a task done, change the calendar and start the
   assistant, suggestions from speech with no request in it, looking back,
   and the offer of a rule after repeated removals.
7. **Skills that listen.** Built: `tell_skill` lists your own skills and
   starts the one that fits, and a run started by speech reads and adds and
   nothing else.
8. **Tasks filed into Automatic threads**, with Adding: Automatic.
9. **Meeting-tool transcripts and call audio**, keeping only your lines.
10. **Notifications**, once Push is turned on for the app in Apple's
    developer portal, which is the project owner's step: one quiet notification per capture,
    one when a question's answer is ready, and one at a time you said.
11. **The name heard on the phone:** the wake-word model, the early cut,
    the urgent recording and the tones. After a model is trained for
    "Virtues" and a day's battery is measured on a phone.

## A fault found on 2026-11-30, and fixed

Slices 1, 3, 4 and 6 were committed with a fault that tests on single tools
did not show. A skill's run is offered tools from a fixed list, narrowed by
what its file names, and `create_task`, `add_note`, `answer_in_chat` and
`suggest_task` were not on that list. The listening skill's file named them
and read as valid, because a chat turn may use tools a run may not, and its
run would have been offered none of them: on a server it would have heard
requests and done nothing.

Fixed in `tools/mod.rs` (`REQUEST_TOOLS`), with a test that reads every
shipped skill that starts itself and fails when a tool its file lists is not
offered to its run. A second fault of the same kind is fixed with it: a
skill's run had no time zone, so a time of day in a task's `due` was read as
UTC. Neither would have been missed by one run on a real server, which is
still owed.

## Open items

Found on 2026-11-30 by reading the plan and the build as a whole.

1. **The skill's name on the Skills page.** The folder is `spoken-capture`,
   so the page would show "Spoken capture", and this plan says no page uses
   that word. It needs a name from the project owner.
2. **The words on the Audio card** (decision 25).
3. **Fewer tools for the capture run.** It has `sql_query` to find a thread
   and to check for a repeat, which lets a model driven by overheard speech
   read any table. Proposed: the gate hands it your active threads' names and
   the open tasks from the last hour, and the run keeps `create_task` alone.
   It is also one model step in place of three.
4. **Scoring.** The invented utterance set needs a way to run the prompt
   against it with no phone. Proposed: a hidden command beside
   `virtues search-eval` that runs one skill's prompt over a file of invented
   rows and prints missed and wrong.
5. **A deleted recording and a thread's Notes page.** The line on the page
   keeps its words and a link that no longer opens. Deleting a record does
   not reach into pages, which the deletion's receipt already says. The day's
   notes do lose the link (`forget_note_sources`).
6. **Notes through the door you open.** `add_note` is given to the listening
   skill only. A request through Siri is a chat turn, and chat has no tool
   for a note, so "Virtues, note that…" said that way is answered and not
   kept as a note. Giving chat the tool also changes what a typed "note
   that…" does.
7. **The other plans.** [thread-agent-plan.md](thread-agent-plan.md) still
   says filing by a model's judgment was cut, and needs a line saying a
   model now files conversations. `skills/AUTHORING.md` has its lines.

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

A second round the same day, on what the plan leaves out.

8. **A chat message by voice.** "a chat message by voice is VERY interesting,
   but that bring up security concerns, esp with other people mimicking your
   voice, esp since we dont have diarization / identification really in it
   now. I say fixed list, grow later for now?" A fixed list from the mic, and
   it grows one kind at a time.
9. **Acting on the outside world.** Never from speech. A message you ask for
   is a draft that waits for your tap.
10. **What you say with no phrase.** A suggestion, one tap adds it.
11. **Skills and sites you made.** They can listen: a skill says what it
    listens for.
12. **How much speech may do.** Two doors: the always-on mic adds only what
    one tap removes; a door you open on your unlocked phone is a chat message
    by voice.
13. **Speed.** "spike if seconds is possible, i know our payloads from ios to
    server are 5 min intervals, but if 'virtues' is heard maybe we can
    expediate that? thoughts?" A spike before any design.
14. **A task with no thread named.** Filed into the matching thread when that
    thread is set to Adding: Automatic; otherwise unfiled with one tap to
    file.
15. **Finding out what was heard.** A line on the day page, with the ones
    your server was not sure about.
16. **Splitting the work.** One skill per job, across sources.
17. **Looking back.** Offered once, and what it finds comes as suggestions.
18. **"Remind me".** A task; a time only if you said one.
19. **Your own rules.** You tell the assistant, and it edits your copy of
    the skill's prompt.

A third round the same day, on the door you open.

20. **A locked phone.** "Full chat, locked or not." The door is a chat
    message by voice whether or not the phone is unlocked.
21. **Where it lands.** One chat per day.
22. **What Siri says back.** What it did; a question's answer waits in the
    chat and is not read aloud.
23. **What you say.** "just 'virtues' loosely?" Read here as: one door, opened
    by any phrase with the name, and the bare name if Siri allows it.

A fourth round the same day.

24. **Which name.** The name you gave your assistant, and "Virtues".
25. **On or off.** On for everyone who records, and the Audio card says so.
26. **What becomes a suggestion with no phrase.** All four kinds offered, and
    the owner added: "and cal things right? or any 'start agent with prompt'
    sort of thing". So also a calendar change, and a prompt the assistant
    runs.
27. **How a skill listens.** The assistant matches the request to the skill.
    No phrases in the skill file.
28. **Tapping a suggestion that does something.** The tap does it. What
    reaches another person stops as a draft for a second tap.
29. **A suggestion with no thread.** In the Inbox and on the day page.
30. **Telling the phone.** Push first; no stopgap over the live connection.
31. **Learning from removals.** Offer a rule after repeats, and never change
    one without asking.

Asked while building slice 3, with the 2026-11-27 decision that a thread
page has no Notes list in front of the owner.

32. **A note for a thread.** One Notes page in the thread's folder, each
    spoken note a dated line on it with a link to its recording.

## Traps

- A request cut by a chunk edge reads as two fragments. Read across the edge
  before deciding.
- The name is also an ordinary English word. "By virtue of" passes the
  gate, and the prompt decides.
- Background media says "remind me" too. The Omni prompt tells the model not
  to write media as the wearer's speech and to list `background_media` in the
  scene. When the scene lists it, the Lite call is told so.
- A gate that does not read `new_rows` lets the prompt see every new row.
  This one reads it, so the prompt sees only the matches.
- A request finished from the end of the transcript before must not be
  made again by that transcript's own run. The prompt leaves a request that
  runs off the end.
- Examples, fixtures and tests use invented speech only
  (`.claude/rules/fixtures.md`). Never quote a real transcript.
