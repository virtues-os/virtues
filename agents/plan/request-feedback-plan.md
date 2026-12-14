# Request feedback: a buzz when your server hears you, and a reminder that comes back

**Superseded 2026-12-14.** This plan gave feedback for requests read from
transcripts, which are retired (see the note at the top of
[semantic-resolution-plan.md](semantic-resolution-plan.md)). A request said
out loud now goes to the live voice agent, which answers out loud. Slice 2
stays: `create_task` takes `remind`, which chat turns use.

**Status:** Proposed 2026-12-08. Slice 2 (spoken reminders remind) is built
on wave and has not run on a server. Nothing else is built. The nine decisions
under "Decided" are the project owner's; the rules, gaps and slices are
proposed. This plan covers what a person sees, feels and gets back after
they say a request out loud. How a request is recognized is in
[semantic-resolution-plan.md](semantic-resolution-plan.md), whose slices 10
(notifications) and 11 (the name heard on the phone) this plan takes over
and changes.

## What it is for

A person says "Virtues, remind me to renew the parking permit on Friday"
and nothing answers. They cannot tell whether the phone heard it, so they
keep the thought in their head and also have to remember to check the task
list later. The reason to say a request out loud is to stop carrying it, and
that only happens when the person knows it was taken.

Silence means four different things today, and the person cannot tell them
apart:

- It worked, and the task is a few minutes away.
- The phone was not recording (a phone call, a muted place, quiet hours).
- The words were transcribed wrong.
- Your server decided it was not a request.

So a feature that works most of the time still feels unreliable.

## The four moments

The person meets the product at four moments. The example is "Virtues,
remind me to renew the parking permit on Friday."

| Moment | What the person wants | Today |
|---|---|---|
| Heard | A sign within a second. No pause and no reply needed. | Nothing. |
| Understood | A line to glance at: "Added: Renew the parking permit, Friday." One tap to change or remove it. | The task appears in the list minutes later. Nothing points to it. |
| Returned | Their phone tells them at the time or place they said. | Nothing, because a spoken request sets no reminder (gap 1). |
| Finished | One tap on the reminder: Done or Later. | Open the app and find the task. |

The same four moments apply when your server starts: it notices something,
tells you at a time you can act, and you finish with a tap. A spoken request
is the smallest complete case.

## Decided

The project owner, 2026-12-07 and 2026-12-08.

1. **No Siri.** "No to siri." The mic is the only way in by voice, as in
   decision 33 of the semantic resolution plan.
2. **A buzz in place of a tone.** "what about a buzz instead of a tone? I like this
   idea because its softer, like a 'special virtues type of buzz' that's
   recognizable". This replaces the tones in slice 11 of the semantic
   resolution plan.
3. **A reminder is for a time or a place.** Asked "Should a task's reminder
   take a place ('when I get home') as well as a time?", the owner answered
   "Yes, time or place".
4. **"Remind me" with no time or place comes back in one hour.** "Yes, good,
   but no edges, just always 1 hour to start". There is no night rule. This
   replaces decision 18 of the semantic resolution plan, where such a task
   had no date. It applies to "remind me" and its kin only: "add oat milk to
   the shopping list" and "note to self" get no reminder.
5. **CarPlay is out of scope.** "dont worry about carplay no one cares about
   that core loop".
6. **A said time also plans the task.** Told that the build made "remind me
   at five" a reminder only, the owner asked "put on calendar as a task
   right?". So a reminder at a time the person said also puts the task on
   the calendar at that time. A day alone and "in an hour" plan nothing.
7. **A day with no time reminds at 9 am.** Asked to confirm, the owner
   answered "yes".
8. **Done goes on the widget, needs you is a notification.** On the split in
   "The Lock Screen and the widget", the owner: "great overlap idea with
   what/where for the widget vs notification. yes done go to widget and
   needs you notifications only".
9. **Speech plans a task on the Virtues calendar only.** Asked whether a
   spoken reminder should also create a Google Calendar event, the owner
   answered "Virtues calendar only". The listening skill does not get
   `calendar_event`, so nothing said near the phone writes to Google.

## What exists today

Read from the code on 2026-12-08.

- **Listening.** `skills/spoken-requests` runs on each new phone transcript
  with any words in it, and its prompt decides whether it holds a
  request. It adds tasks and notes with `create_task` and `add_note`.
- **Recordings.** The phone cuts a recording every five minutes
  (`chunkSeconds` in `Audio.swift`). Your server sees nothing said until the
  recording that holds it ends.
- **A task's times.** `create_task` reads `due`: a day becomes the deadline
  (`due_on`) and a day with a time becomes the planned time (`planned_at`).
  It reads `remind` (slice 2): a time, a day, or `in an hour`.
- **Reminders.** `app_task_reminders` holds the times a person asked to be
  reminded of a task. The task page's route adds one
  (`POST /api/tasks/:id/reminders`), and so do `create_task` and
  `update_task`. The column is a time; there is no place.
- **The widget.** The Recording widget (`VirtuesControls/RecordingWidget.swift`)
  is on the Home Screen and the Lock Screen. It says whether the phone is
  recording and how current your server is, from what the app writes into
  the App Group. It shows nothing your server did.
- **Notifications.** `api/notices.rs` lists your server needing a look, an
  invite you have not answered, a reminder come due, and a spoken answer that
  finished late. Texts left the list on 2026-12-09 (owner: "No pushes for
  texts"). The Mac app asks
  every minute. The phone asks after each upload that delivered records and
  posts them as local notifications with the default sound
  (`NoticePoster.swift`). A notice can be five minutes late, fifteen on
  cellular or in Low Power Mode, and the phone shows nothing while recording
  is off or the app is closed.
- **Apple push.** Built on `wave` on 2026-12-08 and in no release. Your
  server sends each phone with a push address the notices above through
  virtues-api, and the phone posts only the ones it was not sent. Not yet
  tried on a phone. See [reminders-plan.md](reminders-plan.md).
- **The day page.** It does not list what your server heard.
- **On the phone.** No word spotter and no buzz.

## Rules proposed

The test for each choice: after speaking, can the person stop thinking about
it?

1. **A buzz is always followed by a result.** Once the phone buzzes, the
   person stops thinking about the request. Your server then says either
   "Added: …" or "I heard you but could not make out the request. Say it
   again." If nothing follows the buzz, the person has let go of a request
   that was lost.
2. **Quiet when it went well, noticeable when it needs you.** The buzz is
   the only signal for a request that went well. The "Added" line arrives
   with no sound and no second buzz. Only "could not make that out" alerts.
3. **The buzz is one fixed pattern**, the same every time, and a second
   pattern for "could not make that out". No setting changes the pattern.
4. **The receipt says when it will come back.** "Added: Call the vet. I'll
   remind you at 3:40 pm." The one-hour default is visible every time and
   one tap changes it.
5. **A reminder tells you once.** Afterwards the task waits in the list.
   Nothing repeats, and nothing is marked overdue.
6. **Each contact is a few words.** No question back and no conversation.

## The Lock Screen and the widget

The project owner, 2026-12-08, asked for the phone to show what your server
has done, such as a task it added or the conversation it is in, on a widget
and in notifications, and named the risk: the two overlap and become
annoying, so a person wants to choose.

Decided (decision 8): each thing shows in one place, by whether it needs you.

| What | Where | Why |
|---|---|---|
| Your server did something and needs nothing from you ("Added: Call the vet. Reminder at 3:40 pm.") | The widget, one line, the newest only | It is there when you look and never interrupts. |
| Something needs you (a reminder come due, "could not make that out", the four kinds) | A notification | It has to reach you. |

With that split the two never show the same thing, so there is nothing to
turn off against the other. A person who adds no widget still gets the buzz
and finds the task in the list. iOS already has the switch for
notifications, and adding the widget is the choice to see the rest.

Open:

- **How fresh the widget is.** It redraws when the app tells it to, and iOS
  limits how often. The app learns of a new task only when it asks for
  notices after an upload. Measure how long "Added" takes to appear.
- **The current conversation.** A Lock Screen is read by whoever is near the
  phone. Proposed: the widget never shows words from a conversation or a
  recording, only what was added and when.
- **A Live Activity** could show "Heard. Adding…" and then the result in the
  Dynamic Island. Not proposed for the first build: an app in the background
  cannot start one without Apple push.

## Gaps and open questions

### What the person gets

1. **A spoken reminder never reminded.** Built in slice 2. "Remind me at
   nine tomorrow" used to set the task's planned time and no reminder, and
   notifications read only reminders. Now `create_task` takes `remind`, the
   skill passes it, and code works out the hour for `in an hour`.
2. **Planned time or reminder?** Settled by decisions 6 and 7 and built: a
   said time is a reminder and the task's planned time, and a day with no
   time reminds at nine that morning (`REMIND_DAY_HOUR` in
   `tools/tasks.rs`).
3. **A task with a reminder to come leaves the Inbox until then.** With the
   one-hour default, every "remind me" task is out of the Inbox for its first
   hour. Proposed: keep that, since the receipt shows it was added.
4. **The receipt is not one of the four notification kinds.** Settled by
   decision 8: "Added: …" goes on the widget and is not a notification.
   Still open: "could not make that out" needs you, so it would be a fifth
   notification kind beside the four the owner kept on 2026-12-01.
5. **Reminders arrive late.** The hour starts when the task is added, which
   is after the recording ends and is transcribed. The phone then learns of
   the reminder only when it next uploads, which can take another 5 to 15
   minutes, and only while it is recording. Apple push fixes this once it
   ships: a reminder then reaches the phone within a minute of coming due.
6. **The buzz reaches you only when the phone is on you.** On a desk it is a
   rattle, and in a bag it is nothing. Open: is that enough to start, or does
   a person wearing headphones also get a soft sound?
7. **Only the name buzzes.** The phone can spot one word, and not "remind
   me" inside any sentence. A request with no name still works and gets a
   receipt, with no buzz. The Device screen needs one line that says so.
8. **A name you gave your assistant gets no buzz.** The word spotter is
   trained for "Virtues" only.
9. **False buzzes.** "Virtual" and "virtuous" will set it off sometimes.
   Open: how many a day is acceptable. Proposed: measure on one phone with
   the buzz off before turning it on for anyone.
10. **Another person says it.** Their voice gets the buzz and adds the task,
    which one tap removes (decision 4 of the older plan).
11. **No buzz has to mean "say it again".** When recording is paused the
    phone is not listening, and no buzz is the correct signal. The person has
    to learn that, so the first-run text and the Device screen say it.
12. **Place reminders.** Open: which places count (proposed: places with a
    name on your map, plus Home and Work), arriving and leaving, what happens
    when your server cannot tell which place was meant (proposed: add the
    task with no reminder and say so in the receipt), and a kind of place
    ("next time I'm at a hardware store"), which is out of the first build.
13. **Late-night reminders.** With no night rule, a request at 11:30 pm buzzes
    at 12:30 am unless the phone's own Focus holds it. Decided as is; look
    again after a month of use.
14. **A reminder has no actions.** A notification cannot be marked done or
    put off from the lock screen. A tap opens the task.
15. **The day page does not list what it heard**, so nobody can check a day's
    requests in one place (decision 15 of the older plan, not drawn).
16. **A switch.** Open: is the buzz on for everyone who records, and where is
    its switch? Proposed: on by default, one switch on the Device screen's
    Audio card.

### What has to be found out or built

17. **Whether iOS will play the buzz at all.** The app would be in the
    background and recording. iOS turns haptics off during recording unless
    the audio session asks for them, and may refuse a custom pattern from the
    background. A local notification buzzes in the background, with the
    standard pattern and a banner. This is the first test, on a real phone,
    because rule 3 depends on it.
18. **Whether the mic hears the buzz.** A vibration next to the microphone
    may land in the recording as noise.
19. **The word spotter.** A model trained for "Virtues", where it runs, its
    battery cost over a day, and its misses in a noisy room. The older plan's
    "The word spotter" section has the two options.
20. **The early cut.** On a hit the phone ends the recording a moment after
    the person stops speaking and marks it urgent, and your server
    transcribes an urgent recording first. Designed in the older plan's speed
    section, not built.
21. **Getting the receipt to the phone quickly.** The phone asks for notices
    when an upload delivers records, which is before the result of that same
    upload exists. So the receipt for an early-cut recording would wait for
    the next upload. Open: the phone asks once more a short while after an
    urgent upload, or the receipt waits for Apple push. The older plan's
    decision 30 chose push first.
22. **Apple push.** The entitlement, the signer and the sender were built
    on 2026-12-08 ([reminders-plan.md](reminders-plan.md), phase 2). Left:
    the key goes into virtues-api's environment, virtues-api is deployed, a
    phone build with the entitlement ships, and someone checks on a phone
    that a reminder arrives. The notification's text crosses Apple and our
    API in the clear until the encrypted payload exists.
    `agents/build/privacy-boundary.md` says so, and the manual has to when
    it ships.
23. **When the hour starts.** Built in slice 2. A transcript has no time for
    each word, only the recording's start, so the hour runs from when the
    task is added, and code sets it. A said time that has passed by the time
    the request is read reminds a minute after the task is added, and a day
    alone whose 9 am has passed reminds in an hour, so a late request keeps
    its reminder.
24. **Storing a place.** `app_task_reminders.remind_at` is required and is a
    time. A place needs its own columns, a check that runs when a visit
    begins or ends, and a measurement of how soon your server learns of an
    arrival.
25. **Lost requests cost more once the phone buzzes.** The audit list in the
    older plan (rows not given back after a restart, a recording that fails
    transcription) has to be closed before the buzz ships, because rule 1
    promises an outcome.
26. **No timing has been measured on a phone.** The older plan's figures are
    read from code. Measure from the end of speech to the receipt on one
    phone before and after the early cut.
27. **The invented set of utterances** owed since slice 1 of the older plan
    is still owed, and now also has to cover reminders with a time, with a
    place and with neither.
28. **The older plan's name is out of date.** The listening skill is
    `skills/spoken-requests`, and `skills/semantic-resolution` now reads
    conversations. Its sections on the gate are corrected; the rest of its
    names, and its slices 10 and 11, still need pointing here.
29. **The daily spending limit pauses runs without a sign.** The skill now
    reads every phone recording with words, several times as many runs as
    before, under a limit of $3 a day. When a limit is reached no run
    starts and no run row says so; the recordings wait until the day's spend
    ages out, and then one run reads the backlog, with reminders late. Measure
    one real day's spend before the buzz ships.
30. **A repeat request loses its reminder.** If the same task was added in
    the last hour, from the app or from speech, and the person then says
    "remind me at five" about it, the run sees it in `tasks_last_hour` and adds
    nothing. It has no `update_task`, so the reminder is not attached.
    Proposed: hand the run the tasks' ids and a tool that only adds a
    reminder to one of them.

## What each persona gets

- **Narrative seeker.** A remark made in passing reaches the written day,
  and they know it did.
- **Quantified self.** A number logged by voice ("Virtues, log two glasses
  of water") gets the same buzz, so they know it was recorded.
- **Tech prosumer.** A recognizable buzz the moment they say the name is
  something to show another person.
- **Recovery.** A reminder arrives only when they asked for one, once.
  Nothing counts misses and nothing is marked overdue.
- **Data sovereign.** The phone spots the name itself. What changes in what
  leaves the server is the reminder text in an Apple push, which the manual
  and `agents/build/privacy-boundary.md` have to state when it ships.

## Slices

1. **Test the buzz on a phone.** A build that buzzes a fixed pattern from
   the background while recording. The result decides rule 3 and gap 17.
2. **Spoken reminders remind.** Built, not run on a server: `create_task`
   and `update_task` take `remind`, and the skill passes a said time, a said
   day or `in an hour`. A said time also sets the task's planned time when
   `create_task` adds it. The task page already shows a task's reminders. It
   works on today's notification road, late by the amounts in gap 5. Left:
   one real request on a server with a phone.
3. **The receipt.** "Added: …" with the reminder time, and "could not make
   that out", after the owner answers gap 4.
4. **The day page lists what it heard.** With it, the newest thing added on
   the widget ("The Lock Screen and the widget").
5. **The name on the phone.** The word spotter, the buzz, the early cut and
   the urgent recording, after the audit list is closed.
6. **Apple push**, by [reminders-plan.md](reminders-plan.md). Built
   2026-12-08; it ships with the next phone and server releases.
7. **Reminders for a place.**
