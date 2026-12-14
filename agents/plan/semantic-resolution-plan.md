# Semantic resolution: what you say, made into tasks, notes and answers

**Retired 2026-12-14 (owner).** Requests are no longer read from
transcripts. A request said out loud goes to the live voice agent
([voice-agent-plan.md](voice-agent-plan.md)), which answers in the moment
and asks before anything is sent or deleted. The transcript path acted on
words said to other people and to other assistants, and answered questions
a second time that had already been asked by typing or in a voice session.
The `spoken-requests` and `answer-resolution` skills, the `add_note`,
`answer_in_chat`, `suggest_task` and `tell_skill` tools, runs marked as said
aloud, and transcription's wake-chunk lane are removed. The rest of this
plan describes the transcript path as it was designed and is kept for the
reasoning. "Messages and email" is still how `skills/semantic-resolution`
works.

**Status:** Proposed 2026-11-30, rewritten the same day as a skill. What
counts as a request and the thirty-four decisions under "Decisions" are the
project owner's; the rest is proposed. Slices 1, 3, 4, 5 and 7 and the first part of
slice 6 are built on wave and have not run on a server. Slice 2, a second
way in through Siri, was withdrawn (decision 33). Slice 5 is the server's waits ("Step 1 in detail"). Slice 1 is: the skill, the runner rule, `create_task`'s source, deletion, the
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
[sessions-plan.md](sessions-plan.md), decision 8). A request is different
because you asked for it, so it acts.

## What this plan covers

The project owner chose to keep these in one plan (2026-11-30):

1. **Requests through the always-on mic**: "Virtues, …" and "remind me",
   made into tasks, notes and answers.
2. **Speed**: the server's waits, then the name heard on the phone.
3. **Suggestions from what was said with no request**, in the Inbox and on
   the day page. This part applies to every kind of conversation, messages
   and email included, and is built with conversation resolution in
   [sessions-plan.md](sessions-plan.md).
4. **Skills that listen**, and your own rules.

## Words

- **You** is the person whose server it is. **The project owner** makes
  product decisions for Virtues; their decisions are quoted.
- **Semantic resolution** is the stage that reads words and decides what
  they mean: a task, a note, a question, a suggestion (decision 34).
  Transcription resolution comes before it and turns audio into words. Today
  semantic resolution reads phone transcripts. Messages and email come
  later, and from those it only suggests.
- **A request** is something you asked your server for out loud, and what it
  made. A task's card says "From what you said at 5:40 pm" (decision 2).
- **The Lite slot** is the cheapest model slot in the registry
  (`crates/virtues-registry/src/models.rs`). No model id appears in code.

## What counts as a request

The project owner, 2026-11-30: "'virtues' mentioned not as a subject generally
'my virtues did xyz etc' but as a recipient by the user, or any 'remind me,
remind myself' therein too w out virtues."

So there are two kinds, and both act:

| Kind | Counts | Does not count |
|---|---|---|
| **Addressed.** You speak to your server by name. | "Virtues, remind me to renew the parking permit on Friday." "Add oat milk to the shopping list, Virtues." "Hey Virtues, note that the spare key is in the blue drawer." | "My Virtues wrote a good summary today." "I was telling Nick about Virtues." "Is Virtues still syncing?" A podcast or a video that says the word. |
| **Self-reminder.** You ask to be reminded or to have something noted, with or without the name: "remind me", "remind myself", "note to self", "don't let me forget", "make a note" (decision 1). | "Remind me to call the vet." "I need to remind myself to send the invoice tomorrow." "Note to self, the gate code changed." "Don't let me forget the charger." | "That reminds me of the trip." "She reminds me of my aunt." "I reminded myself yesterday." "Remind me, what time does it start?" asked of someone in the room for an answer now. |

A statement of intent with no request in it, such as "I have to stop putting
this off", makes nothing. Only an explicit request does.

A question counts only when it is addressed by name: "Virtues, how long
is the drive to the airport?" A question without the name is never one
(decision 5).

## Four kinds of request

What people ask for out loud during a day falls into four kinds, and each
needs a different thing back (decision 36):

| Kind | Example | What you need | Where it lands | Built |
|---|---|---|---|---|
| **Capture** | "remind me to call the dentist", "note: the gate code changed" | A buzz that says it was heard. Done within a minute | The task or note just appears | Yes: tasks and notes (slices 1, 3) |
| **Question** | "when did I last see David?", "how did I sleep this week?" | An answer in seconds | Spoken in your earbuds when they are in, otherwise a notification with the short answer. The full answer is in that day's chat | Partly: the answer is written to the chat (slice 4); nothing reaches you outside the app yet |
| **Research** | "find good espresso grinders under 300 dollars" | "On it" now, the result later | A conversation in the Inbox, and one notification when it is ready | No (slice 12) |
| **Action** | "text Nick I'm running late" | A check before anything goes out | A confirmation showing exactly what will be sent and to whom: "Send to Nick: 'Running late'?" You tap or say "yes" | No (slice 13) |

### Actions need the fast path and a confirmation

An action sends something on your behalf, so it needs the strongest sign
that you meant it. Only a request that starts with the phone's wake phrase
can lead to an action, and every action waits for your confirmation. Speech
heard without the wake phrase never acts: "I should text Nick" said to
someone in the room becomes, at most, a suggestion in the Inbox ("Text
Nick?") that you can tap. Capture keeps working on both paths, as it does
today.

### A short follow-up window

After a wake, the phone listens for about ten seconds more without needing
the phrase again, so a two-step request works: "Hey Virtues, text Nick" /
"Saying what?" / "Running late". The window ends early on a long silence.
How long it lasts and what ends it are open (open item 9).

### Answers come back

A fast wake with nowhere to land feels broken, so the way back matters as
much as the wake phrase. A question's answer is spoken in your earbuds when
they are connected, and otherwise arrives as a notification. Both depend
on Push (slice 10, decision 30). The recording must not hear the spoken
answer as your speech (open item 9).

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
- **A task already shows where it came from.** Its description ends with a
  line that links to the source (`lib/tasks/source.ts`). The record's own
  words and its time are on the record's page, which the link opens.
- **Deleting a record** goes through `api::deletions`, which also takes the
  record's quoted lines out of suggestions (`forget_quotes`). Tasks were not
  covered.
- **Meeting tools write transcripts too** (Fathom, Fireflies, Granola), with
  speaker names. The Mac's call audio will reach the same table with your
  side on its own channel ([call-audio-plan.md](call-audio-plan.md)).
- **CarPlay pauses the mic.** The app releases its audio session while a
  car's audio is the route (`pausePorts = [.carAudio]` in `Audio.swift`), so
  the car keeps its sound. In a CarPlay car the always-on mic hears nothing,
  so a request said there is not heard (open item 6).
- **A chat turn runs on the server in its own task** (`spawn_turn_driver` in
  `api/chat.rs`) and finishes whether or not an app is watching.
- **Nothing reaches the phone.** APNs is not enabled
  ([reminders-plan.md](reminders-plan.md)), so your server cannot tell you a
  request landed.

## How it is built: one skill

Spoken requests are a skill, `skills/spoken-requests/SKILL.md`. The rules about
what counts live in its prompt, in prose. Its gate only keeps phone speech and
adds what the prompt needs to look up. Code keeps only what must hold every
time, inside the tools.

| Part | Where | What it does |
|---|---|---|
| Trigger | `trigger: new data_communication_transcription` | wakes on each new transcript |
| Gate | SQL in the file | keeps phone transcripts with more than five words, and a shorter one after a recording with words; adds the end of the transcript before, the open projects and the open tasks added in the last hour; no rows means no model call |
| Prompt | the body, on the Lite slot | decides which recordings hold requests, writes each as a task or a note, picks a named project from the gate's list, skips a request already made in the last hour |
| Tools | `create_task`, `add_note`, `answer_in_chat`, `suggest_task`, `tell_skill` | `create_task` takes the transcript as the task's source and the quote as its notes |

### The gate

It reads `new_rows` and keeps every phone transcript with a word in it. For
each it returns its id, when it started, its text, how many voices it heard,
its sounds, the last 400 characters of the phone transcript before it when
that one started less than ten minutes earlier, the open projects as routes
and names, and the titles of the open tasks added in the last hour. It
matches no words: the prompt decides what counts.

The project owner, 2026-12-08, on dropping the word list: "phone recordings
that contain speech, more than like 5 words or something too". A review found
that a request said alone in a quiet room ("Virtues, add oat milk") is
shorter than five words, and recordings of one to five words are a small
share of the total. Asked whether the gate should read any phone speech, the
owner answered "Yes, any words".

A gate that reads `new_rows` decides what the prompt sees. The runner hands
the prompt the gate's rows and not every new row, so transcripts with no words
never reach the model.

### Chunk edges

A request said across two recordings reads as two fragments. The prompt is
told to leave a request that runs off the end of a transcript, and to finish
one that starts in the end of the transcript before. Each run reads its own
transcript and the end of the one before, so no state waits between runs.

### What the prompt is told

Your rule and the examples in "What counts as a request", all invented. For
each request: write the title as a short task in your words, the day or time
you said as a date in your zone, the thread you named if one matches an active
thread, the quote in the notes, and the transcript as the source. A request
said by someone else to you ("Can you remind me to…") is not yours. The same
request already made as a task in the last hour is skipped.

## What a request makes

- **A task**, for every task request. Its source is the transcript
  (`source_url = /record/communication_transcription/<id>`), its notes hold
  the quote, and its description ends with a line that links to the
  transcript (decision 2). The run's record lists it as made.
- **A note**, for every note request. It goes into that day's notes on the
  day page, the ones "Write a note" writes (`wiki_notes` on the day), as your
  note in your words. It keeps the recording it was said in, which the day
  page does not show yet (`add_note`,
  `tools/notes.rs`). The day is the one you said it on, in your zone.
  A note for a thread you name goes on a page called Notes in that thread's
  folder (decision 32), one dated line per note with a link to the recording:
  "Jan 3, 2030: The boiler was serviced." The page is found by its name among
  the thread's pages and made on the thread's first note. A page you renamed
  is yours, and the next note makes a new Notes page. A thread note is not
  also written to the day's notes.
- **A chat with the answer**, for a question addressed by name. The question
  is written into that day's chat as your message (`answer_in_chat`,
  `tools/answers.rs`), and the
  `answer-resolution` skill answers it there on the Standard slot. Its file lists
  three tools, and all three only read: `think`, `sql_query` and
  `semantic_search`. Its run is started as one said aloud, so those three
  are all it is offered: it cannot keep a note for its later runs, which
  every later answer would read. A test holds it to those. The listening run does not wait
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

Once your phone can get notifications, each request sends one quiet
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

Nothing is heard while the mic is muted by the schedule, a muted place or
the Control Center pause, because nothing is recorded.

## Without a model

The gate matches no words and never makes a task by itself. With no Lite slot, a spending
limit reached or a failed call, the run fails and shows on the skill's page.

A run that fails or stops on its limit gives its rows back, and they are
tried again with the next rows, up to three times (slice 5). Two cases still
lose a request without a sign: a server restart during the run, and a
recording whose transcription was given up on (see the audit's list).

## Deleting

Deleting a transcript through `api::deletions` takes it out of every task
that names it as a source: the source link goes, and so do the notes when the
assistant wrote them and nobody has edited them since (decision 6). The task
stays in your list. This holds for a task made from any record.

## What leaves the server

The transcript already left as audio to the Omni slot's provider. The skill's
run sends each phone transcript with words in it, the end of the transcript
before, your local time, the names of your open projects and the titles of
the open tasks added in the last hour, to the Lite slot's provider. A question goes to the chat slot's provider as any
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
- **Tech prosumer:** the tone when the name is heard, and the request
  landing seconds later.
- **Recovery:** suggestions state what was said and never count, rank or
  repeat. "Something another person promised you" is one suggestion. It does
  not keep watch on that person. And "something you said you would do" never comes
  back after you set it aside. No suggestion names a slip or a streak.
- **Data sovereign:** the name is heard by a model on the phone, and the
  manual says what each later step sends.

For the four kinds of request and the two paths:

- **Narrative seeker:** asks about their own life aloud and hears the
  answer back in words.
- **Quantified self:** "how did I sleep this week?" answered with the
  number, and a chart in the day's chat.
- **Tech prosumer:** a text sent hands-free from the car, with a buzz and a
  confirmation, is the thing people show others.
- **Recovery:** nothing acts unless asked with the wake phrase, and an
  overheard "I should…" is at most a quiet suggestion with no follow-up.
- **Data sovereign:** a confirmation shows exactly what an action sends and
  to whom before it goes, and the manual lists what research sends.

## Which name it listens for

Settings lets you rename your assistant. The mic listens for the name you
gave it and for "Virtues" (decision 24). The gate reads the name from
`app_assistant_profile.assistant_name`, which is "Virtues" until you change
it, and the transcription prompt is given it so it is spelled
the way you spell it. Slice 1 as built knows only "Virtues".

There are two paths, and both hear the name (decision 37):

- **The fast path** is the phone hearing "Hey" and the name: "Hey Virtues"
  until you choose a name of your own, then "Hey" and that name. The phone buzzes, cuts the recording and uploads it at once, and
  the request lands in seconds. Only this path can lead to an action.
- **The slow path** is your server reading ordinary transcripts, as slice 1
  does today. "Virtues, remind me…" and "remind me…" are caught within a few
  minutes. Nobody has to learn the right phrase; the full phrase is only
  faster.

"Hey" goes in front because a short name on its own wakes the phone too
often. "Virtues" is about five speech sounds, and ordinary English words
sound like it. A spike outside this repo trained both "Virtues" and "Hey
Virtues" with the same recipe (synthetic speech, CPU only): "Hey Virtues"
woke on sound-alike words about a third as often, never woke on sentences
that mention "Virtues" in passing, and heard about 10 points more voices
at the same false-wake rate. Most names people choose are short, so the
prefix matters more once names are their own. The bare name on the phone
can come later, if recordings of real people show it is good enough.

A wake-word model is trained for one phrase, so a new model is trained
each time you choose a name, and the phone downloads it (decision 35).
Until it arrives, the name works through the slow path. The app ships
with a "Hey Virtues" model, so the fast path works on the first day, and
choosing your own name is in the first version too (decision 38).

### Choosing a name

Settings helps you pick a name the phone can hear without waking by
mistake:

- **Advice beside the field.** Two to four syllables, sounds that are not
  common together, and not a word you use in ordinary speech. Invented names
  work best.
- **A check against your own speech.** Before the name is saved, your
  server counts how often it appears in the last 30 days of your
  transcripts and says so: "You said 'Max' 12 times last week. It would
  wake often. Try another?" It catches a name you say at work, and the name
  of someone you talk to. The count runs on your server and is shown only
  to you.
- **The count is advice.** You can keep a name the check warns about.

Where the model is trained is open (open item 8).

### Saying the name a few times

When you choose a name, the phone asks you to say it five times (open
item 12), so the
model learns your voice as well as synthetic ones (decision 38). The
recordings are taken the way the phone will hear you in a day: a few aloud
with the phone in your hand, a couple with the phone in your pocket, and
at your normal speed and volume. The app says how many are left and asks
again for a take that was too quiet or cut off.

The takes go to your server, which mixes them, many times over and with
noise and echo added, into the training clips for your name. They are
your recordings and are kept with your other audio, and deleting the name
deletes them. If training runs on your server (open item 8), they never
leave it.

This also answers the largest gap the spike found: models trained only on
synthetic speech hear real voices least well, and these are real takes of
the voice that matters most. How many takes, and how much they help, is
measured before it ships (open item 12).

## On by default

Listening is on for everyone who records audio, and the Device screen's Audio
card says so in one line (decision 25). The skill can be turned off on its
page, and it is capped at $3 a day. The line's words are open.

## One door

The always-on mic is the only way in by voice (decision 33). The phone's mic
cannot tell who is speaking, so anyone near the phone may have said it, and
what a spoken request may do is held to that (decisions 8 and 12).

A spoken request may add things one tap removes: a task, a note, a row in a
skill that listens, a chat that answers a question. It never edits, finishes,
deletes or sends, and nothing you say reaches another person.

A question is answered with tools that only read. The run that answers it
(`skills/answer-resolution`) may not add, change or finish anything.

Anything more than adding is done in the app, by typing.

## Skills that listen

A skill or a site you made can take spoken requests (decision 11). "Virtues,
log two glasses of water" runs your water log; "Virtues, add forty dollars for
gas to the trip budget" runs the budget.

The assistant matches the request to the skill (decision 27). A skill writes
no phrases. When a request addressed by name is not a task, a note or a
question, the listening skill asks for the skills that can take one
(`tell_skill`, `tools/heard.rs`): the ones you made, or had the assistant
make, that are on, have a prompt and run no program. It sees each one's
name and description,
and starts the one that plainly fits with your words as its message. "Log
water", "I drank two glasses" and "add water" all reach the same skill. When
none fits, nothing runs.

A run started this way may only add, which keeps to the mic's rule.

- Whatever the skill's file lists, the run is offered the tools that read
  and the one that writes its own tables. It is not offered the tool that
  keeps notes for its later runs.
- The writing tool takes an INSERT into the skill's own tables alone: no
  UPDATE, no DELETE, no `ON CONFLICT … DO UPDATE`, and no other skill's
  table.
- A skill's program is not held to any of that, so the runner refuses to
  start one from speech (`skill_runner::said_aloud`). A skill could once run
  once for each project; that setting went with the morning pass on
  2026-12-02.
- When the run ends it starts no other skill. A skill that follows it
  (`after <skill>`) starts after its next ordinary run.

A skill that needs more to do its job says so in its run and does nothing.
The run's history shows the words it was given.

Rows that speech added are read later by whatever reads that table: your
other skills, on their own schedules and with their own tools. Nothing marks
a row as added by speech.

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
| `spoken-requests` | requests you make out loud: tasks, notes, questions, your own skills | this plan; reads phone transcripts |
| `semantic-resolution` | one read of each message conversation, email thread and AI chat: title, summary, headings, links, project filing, and tasks offered and never added | a program on the Lite slot (`sessionize/summaries.rs`), an hour after each conversation goes quiet and again as it grows |
| `answer-resolution` | answers a question you asked by name, from your records | a skill on the Standard slot that only reads, started by `spoken-requests` |
| people and places | who and where a record is about | core code, by rules (`entity_resolution/`) |

Cutting conversations, ids and entity matching stay in code, because they
must give the same answer every time.

On 2026-12-01 the project owner asked for the written half to join this
stage and for entity resolution to run before it. [resolution-pipeline-plan.md](resolution-pipeline-plan.md) sets the
order: entity resolution and the conversation cut became skills, and one
pass per conversation, `semantic-resolution`, replaced the titling loop and
the written skill. Read it before changing this table.

## Messages and email

Semantic resolution reads what you write as well as what you say (decision
34). The written half is the per-conversation pass, `skills/semantic-resolution`,
kept apart from spoken requests because what it reads needs less trust than
what you say to Virtues by name.

- **It only offers.** Other people wrote much of a conversation, and what you
  wrote was to someone else, so a text that says "Virtues, remind me to…" is
  not you asking. The model has no tools; the pass's code offers each task it
  names through the suggestion gate and does nothing else with it. A test
  holds the skill to no tools.
- **What it reads.** A message conversation (`data_message_session`) or an
  email thread (`data_email_session`) an hour after its last message, in the
  same call that titles it. A message conversation counts only when two or
  more people wrote in it, and an automated email is left out. An AI chat is
  read for its title and offers no task.
- **What it offers.** A task someone asked of you that you did not turn down,
  or a task you said you would do. The Inbox says "A possible task from your
  messages: Send Nick the slides" or "…from your email: …", and its evidence
  line opens the conversation. One tap adds it.
- **A conversation that starts again** after an hour's quiet is read again
  from its start, at most once every three hours. A task already offered
  from the same conversation is refused as a repeat, in the same words or
  in others (`api::suggestions::same_task`): the titles are one task when
  the words after the verb are the same, or the verbs match and one title's
  words are all in the other.
- **What it shares.** The skill is held to $3 a day. Suggestions with no
  thread have no daily limit: until 2026-12-02 they were held to five a day
  across speech and conversations, and one refused for the limit was never
  offered again.

The other kinds in "What you say with no phrase" (a promise made to you,
something you finished, a calendar change, a prompt for the assistant) are
not built for either half.

## Where a task goes when you name no thread

"Remind me to call the vet", and you have a thread called Dog. When Dog is set
to Adding: Automatic, your server files the task there and says why. Otherwise
the task stays unfiled with one tap to file it (decision 14). This is the rule
conversations follow. Adding: Automatic is hidden today
([thread-agent-plan.md](thread-agent-plan.md), decision 10), so this arrives
with it.

## What "remind me" means

A task with a reminder. Decision 18 is replaced by decisions 4, 6 and 7 of
[request-feedback-plan.md](request-feedback-plan.md): with no time said, the
reminder comes an hour after the task is added; a day alone reminds at 9 am;
a said time reminds then and also plans the task for then.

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
| The skill's run on the Lite slot | a few seconds | estimate |

Added up: about a minute and a half at best, about five and a half minutes
typically, about ten at worst.

### Three steps, cheapest first

1. **Take the waits out of the server.** No phone work. Transcription starts
   when a recording arrives, without waiting for the tick. Semantic resolution starts when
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
   (estimate), and the skill's run.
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
   three times, and after that the run's page says how many rows it gave up on.

Recordings from the last fifteen minutes are transcribed before a backlog,
so a phone that was offline for hours does not put what you just said behind
everything it missed.

**What it gives.** A request reaches your list after the rest of its
recording and about half a minute: the upload, about 17 s of transcription on
the flex tier, and the skill's run. Best case about half a minute, typical
about three minutes, worst about five and a half. Every skill that waits on
another gets the same gain, such as a skill that waits on new transcripts or
new messages.

**What it cost.** One migration (`app_skill_taken`, and `after` among the
triggers a run row may name), one trigger form in the skill reader with its
lines in `skills/AUTHORING.md` and `agents/build/skill-shape.md`, and the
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
  trained for each name you choose (see "Choosing a name").
- **Apple's on-device speech recognizer.** No training, but it is built for
  short sessions, and running it all day costs far more battery.

A false wake costs one early cut and one short transcription, and the
server still decides whether anything was asked. "Virtuous" and "virtual"
will wake it sometimes while the name is "Virtues".

The spotter's battery cost is expected to be small next to what the app
spends today. The mic, the audio tap and the awake process are already paid
for while recording, so the spotter adds only its own arithmetic on 16 kHz
audio. Running it only on audio that holds speech makes that smaller. This
is an estimate until the day on a phone below measures it.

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
   task sources, the source's line at the end of a task's description, the spelling
   rule, the privacy row. Before it ships: an invented set of utterances,
   positive and negative, scored for missed and wrong tasks, and latency
   measured on a phone.
2. **Withdrawn.** A second way in through Siri, the Action Button and
   Shortcuts, as a chat message by voice (decision 33). Its server entry was
   removed.
3. **Notes.** Built: `add_note` writes into the day's notes, or onto the
   Notes page in the folder of a thread you name, and the skill keeps a note
   when you ask for one.
4. **Questions addressed by name** through the mic. Built: the question is
   written into that day's chat and the `answer-resolution` skill, which can only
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
   gone after a week. Not built: the lines on the day
   page, the kinds that mark a task done, change the calendar and start the
   assistant, suggestions from speech with no request in it, looking back,
   and the offer of a rule after repeated removals.
7. **Skills that listen.** Built: `tell_skill` lists your own skills and
   starts the one that fits, and a run started by speech reads and adds and
   nothing else.
8. **Tasks filed into Automatic threads**, with Adding: Automatic.
9. **Meeting-tool transcripts and call audio**, keeping only your lines.
10. **Notifications**, once Push is turned on for the app in Apple's
    developer portal, which is the project owner's step: one quiet notification per request,
    one when a question's answer is ready, and one at a time you said.
11. **The name heard on the phone.** One slice, in the first version
    (decision 38): a "Hey Virtues" model shipped in the app; the early cut,
    the urgent recording, the buzz and a switch to turn the wake phrase off;
    choosing a name, with the advice and the check against your own speech;
    saying it a few times, in hand and in pocket; training on your server and
    the phone downloading the model (decision 35). Before it ships:
    recordings of real people saying the phrase, the gain from a few takes
    measured, training that fits a box's memory, and a day's battery and
    false wakes measured on a phone.
12. **Research by voice.** A request to look something up starts a run that
    writes its result as a conversation in the Inbox and sends one
    notification. Needs Push (slice 10).
13. **Actions by voice.** Fast path only, a confirmation every time, and the
    follow-up window. Sending a text is the first action. Needs slice 11.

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

## What the audit of 2026-11-30 found

Four reviewers who did not write the code read the chain from an uploaded
recording to what the app shows. Nothing was run.

Fixed the same day, each with a test:

- A run started by speech ran the skill's program, with its credentials and
  network, before the add-only limit applied. A skill that runs once for
  each thread got its full tools. Both are now refused.
- The listening run and the answering run could each rewrite their own
  memory, which goes into every later run's prompt, so a sentence said near
  the phone could leave standing instructions. Neither is offered the tool
  now (`HEARING_TOOLS` in `tools/mod.rs`; the answering run is started as
  said aloud).
- An add-only INSERT could name another skill's table, because the writer
  login may write them all. The statement's target is now read
  (`adds_to_own` in `tools/sql_write.rs`).
- A run started by speech started the skills that follow it.

Fixed next, each with a test except the first:

- **`after ios-ingest` never fired.** The ingest program reported no record
  count, and a run starts its followers only when it has one. It now reports
  the rows each stream wrote (`skills/ios-ingest/src/main.rs`). Not tested end to
  end: no test runs the ingest program.
- **A restart lost a run's rows.** A run keeps its batch on its row
  (`app_skill_runs.batch`, migration 0141), and on boot the rows of every run
  still marked running go back before it is marked interrupted
  (`watch::give_back_interrupted`).
- **An outage abandoned recordings.** No connection, an empty wallet, a
  lapsed subscription or a gateway that is down no longer counts as one of a
  recording's four transcription attempts. The drain stops and the
  recordings wait (`unavailable` in `transcription-resolution/src/transform.rs`).
- **A retried run wrote things twice.** `create_task` keeps the task already
  made from the same record with the same title or quoted words, `add_note`
  the note with the same record and words, and `tell_skill` does not start a
  skill again for the same record and request (`app_skill_runs.said_source`).

Fixed on 2026-12-01, each with a test:

- **A run that ran out of steps dropped requests.** A run over a data
  trigger's rows that reaches its step limit now stops as on its spending
  limit and gives its rows back, and the next run reads the requests it did
  not reach (`agent_outcome`). Any other run that uses its last step still
  ends with the answer it gave.
- **The prompt described `create_task` wrongly.** It now passes `tasks`, a
  list, with an invented example.
- **Answers went missing.** A day's chat you deleted gets no more questions:
  the next question that day makes a new chat. An answer a restart cut off is
  started again when the scheduler starts (`answers::resume_cut_off`), and
  each answer has a fixed id, so it is written once. An answer stopped by its
  spending limit after it was written keeps its words. A request for a skill
  that is busy waits for the running run to end, up to ten minutes, and is
  not dropped.
- **A deleted recording left its words behind.** A repeating task's next one
  carries the first one's source, so deleting the recording reaches it, read
  along the chain of tasks each one repeats. The runs a spoken request
  started lose the request and their reply (`forget_said_runs`); the
  answering run now names its recording too.
- **A source could be any record.** A tool told what something came from now
  takes only a record the run's gate handed it, by the gate's `source`
  column (`ToolContext::from_this_run`).
- **A question was stored as your message.** It is still in your turn, so the
  chat alternates, but it reads "Heard at 5:40 pm: “…”", so neither you nor a
  later turn takes it for something you typed.
- **A valid INSERT was refused** when a value held "update", "delete" or
  "truncate". The statement is read with its quoted values, quoted names and
  comments taken out (`code_only`).

Not fixed:

1. **A request your server was unsure of is offered once, ever, per title.**
   Left while suggestions that settle themselves are being built in the same
   file ([inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md), slice
   5). Once a suggestion whose moment passed is marked withdrawn, a repeat
   check that skips those rows lets it be offered again.
2. **The listening run's own summary** ("Added: Water the ferns") stays in
   its run history after the recording is deleted. Its batch names the rows
   it read, not which words its summary came from.

## Open items

Found on 2026-11-30 by reading the plan and the build as a whole.

1. **Other sources.** Meeting-tool transcripts and the Mac's call audio are
   in the transcript table and the spoken gate leaves them out (slice 9).
   Chats imported from other assistants (`data_ai_chat_session`) are read by
   neither half.
2. **The words on the Audio card** (decision 25).
3. **Fewer tools for the skill's run.** Built: the gate hands the run your
   open projects and the open tasks added in the last hour, and the run has
   no `sql_query`, so a model driven by overheard speech reads no table.
4. **Scoring.** The invented utterance set needs a way to run the prompt
   against it with no phone. Proposed: a hidden command beside
   `virtues search-eval` that runs one skill's prompt over a file of invented
   rows and prints missed and wrong.
5. **A deleted recording and a thread's Notes page.** The line on the page
   keeps its words and a link that no longer opens. Deleting a record does
   not reach into pages, which the deletion's receipt already says. The day's
   notes do lose the link (`forget_note_sources`).
6. **A CarPlay car.** The app lets go of the mic while a car's audio is the
   route, so nothing said there is heard. With one door, a request in a
   CarPlay car needs the app to keep the mic in the car. It lets go today so
   the car keeps its sound, and what keeping the mic does to that sound has
   not been tried. Not decided.
7. **The other plans.** [thread-agent-plan.md](thread-agent-plan.md) still
   says filing by a model's judgment was cut, and needs a line saying a
   model now files conversations. `skills/AUTHORING.md` has its lines.
8. **Where a name's model is trained.** On your server, which keeps the
   name on it but may take a long time without a GPU, or on a Virtues
   service, which is faster and sends the name off your server. A service
   needs a row in [privacy-boundary.md](../build/privacy-boundary.md) and a
   line in the manual. Not decided.
9. **The live loop.** How long the follow-up window lasts and what ends it;
   how the phone decides the request is over (one and a half seconds of
   quiet suits a reminder, but a question can pause longer); whether
   iOS plays a custom buzz from the app while it records; and keeping the
   spoken answer out of the recording.
10. **How an action is confirmed and sent.** The iPhone app cannot send a
   text by itself: iOS shows a compose sheet and you tap Send. The Mac app
   can send through Messages (`send_imessage`) but only while it is
   connected. Which route a voice action takes, where the confirmation
   appears (a notification with buttons, or a spoken "yes"), and what
   happens when "Nick" matches two people are open.
11. **What leaves the server for research and actions.** Research sends
   its queries to a search provider and a model provider, and a text goes
   to its recipient. Each needs a row in
   [privacy-boundary.md](../build/privacy-boundary.md) and a line in the
   manual before it ships.
12. **Real recordings and the gain from your own takes.** The
   synthetic-speech models hear only about 60-70% of voices from an engine
   they were not trained on. Recordings of real people saying "Hey Virtues"
   are needed for the shipped model, kept off every repo. For names you
   choose, a test with synthetic stand-in voices found five takes lifted
   recall at a strict setting from about 70% to about 95%, and for the
   hardest voice from about 10% to 75%, with false wakes unchanged; three
   takes helped less. So the app asks for five. On one person's real
   recording through an iPhone, the base model already heard 72-80% of
   takes at that setting, and five takes added about 8-10 points. Mixing
   each take in about 60 times kept false wakes flat; 150 times raised them
   by half. After enrollment the bare name also woke it, which matters for
   a name you also use for a person. More people, on more days, are still
   needed.
13. **Training on a box.** With names in the first version, every box that
   changes its name trains a model. The spike's recipe peaks at about 4.5 GB
   of memory and, with the second speech engine, an estimated one to two
   hours on one box core. Both need to come down before it ships, and the
   training must run at low priority so the box stays responsive.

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
   request.
6. **A deleted recording.** The task it made stays and loses its quote and
   link.
7. **Confirmation.** One quiet notification per request once the phone can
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
12. **How much speech may do.** The always-on mic adds only what one tap
    removes. The second door chosen with it was withdrawn (decision 33).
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

A third round the same day, on a second way in through Siri.

20 to 23. Withdrawn with it (decision 33). One of them still stands for the
    mic: a day has one chat, where a question you asked aloud is answered.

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

After the audit of 2026-11-30.

33. **One door.** "rm siri and shortcuts and app intent. no one uses siri.
    we'll hijack it, one door right?" The always-on mic is the only way in by
    voice. Read here as: the app already has the mic while it records, and
    that is where a request is heard.
34. **The name.** "shouldnt this exist for all semantic things though, like
    imessages and emails too, not just verbal, so 'semantic res'?" and
    "Rename to semantic-resolution, now." Then: "Semantic resolution is
    good, but it should be for all semantic things and not just transcript."
    The stage and the skill are semantic resolution. Migrations 0133 and 0139 cite this plan by its
    earlier file name, `spoken-capture-plan.md`; a migration that has run is
    not edited.

After the speed spike, 2026-12-08.

35. **The name on the phone.** The owner: "I suspect the wake word on device
    should be the user's assistants name that's configurable". Then, to
    training a model for each name, advice on choosing one, and checking the
    name against your own speech: "Yes -- good guidance for the users for
    sure." Decision 24 is unchanged for the server, which still listens for
    both names in transcripts.
36. **Four kinds of request.** Capture, question, research and action, each
    with its own way back to you; actions only from the wake phrase and
    always confirmed; a short follow-up window. The owner, to that
    proposal: "Wonderful, put these in the plan/doc. Great analysis of
    'what spoken resolution' really is about: Capture, Question, Research,
    Action."
37. **Two paths.** The owner: "hey + virtues (fast path)" and "virtues
    (slow path)". The phone listens for "Hey" and the name; the server still
    hears the bare name in transcripts. Later, "Hey" and the name you
    chose (decision 35).
38. **Names in the first version.** The owner: "I take it back. V1
    includes user-wake word creation as well. We ship with 'virtues' but
    user can change to their assistants name and train by saying it a few
    times w phone in pocket, aloud, normally, etc." So the first version
    ships the "Virtues" model and lets you choose a name, which you train by
    saying it a few times. Read with decision 37, the phone listens for
    "Hey" and the name.

## Traps

- A request cut by a chunk edge reads as two fragments. Read across the edge
  before deciding.
- The name is also an ordinary English word ("by virtue of"). The gate
  passes all phone speech, and the prompt decides.
- Background media says "remind me" too. The Omni prompt tells the model not
  to write media as the wearer's speech and to list `background_media` in the
  scene. When the scene lists it, the Lite call is told so.
- A gate that does not read `new_rows` lets the prompt see every new row.
  This one reads it, so the prompt sees only phone transcripts with words.
- A request finished from the end of the transcript before must not be
  made again by that transcript's own run. The prompt leaves a request that
  runs off the end.
- Examples, fixtures and tests use invented speech only
  (`.claude/rules/fixtures.md`). Never quote a real transcript.
