# Voice agent: talk to your assistant out loud, from the chat or after "Hey Virtues"

**Status:** Proposed 2026-12-09. The owner has not decided anything in
this plan yet. Slice 0 ran on a Mac and on the owner's iPhone on 2026-12-09
(see "What slice 0 found"). Gaps 1 and 2 are answered, gap 3 is answered in
part, and gaps 4 and 5 are answered in part. Slices 1, 2, 5 and 7 are
built, and slice 3's native transport is written but has not run on a
phone (see "What slices 3, 5 and 7 built"). The owner asked for three things: a live
voice agent in the chat on Grok Voice 3.0, a short spoken greeting after
"Hey Virtues" on the iPhone that fits the assistant's personality, and a
back-and-forth that can do what a chat can do ("add a task", "look this
up", "find out and let me know"). Everything else here is proposed.

This plan extends [request-feedback-plan.md](request-feedback-plan.md). That
plan covers the silent path: the phone hears "Hey Virtues", buzzes, cuts the
recording early, and `skills/spoken-requests` acts on the transcript a
minute later. This plan adds a second path that answers out loud while you
are still talking. The silent path stays as it is for anyone who leaves
talk back off.

## What it is for

Today a spoken request gets a buzz and, minutes later, a task. You cannot
ask a question and hear the answer, correct a misheard word, or follow one
request with another. A voice conversation does all three. It also covers
the moments when typing is awkward: walking, cooking, driving.

A person says "Hey Virtues", pauses, and hears "Hey, what's up?" They say
"add oat milk to the shopping list and remind me tonight." They hear "Done.
I'll remind you at seven," and can keep going: "what did Nick say about
Saturday?" The whole exchange is a chat in Recents afterwards, with the task
and anything the assistant looked up, the same as a typed chat.

## Why Grok Voice 3.0

- It led Artificial Analysis's speech-to-speech index on 2026-12-09 among
  the realtime models the Vercel AI Gateway serves, and it completed the
  most tool-use tasks of those models in that benchmark. Two models off the
  gateway scored higher.
- It is the only realtime model the gateway lists as zero data retention on
  every route (`zdr: all`) on 2026-12-09. Dictation already pins zero
  retention into every token (`services/virtues-api/src/routes/client_secret.rs`),
  and the OpenAI, Google and ElevenLabs realtime models would fail that pin.
- It supports tools and reasoning over the gateway's realtime WebSocket.

The model still comes from a slot (decision 1), so it can change without a
code change when a better zero-retention model appears.

## How it works

Audio goes from the phone to the gateway and back. The work happens on your
server.

```text
iPhone ──audio──▶ Vercel AI Gateway ──▶ xAI (Grok Voice 3.0)
  │  ◀──audio + tool calls──┘
  │
  └─ tool call "ask_virtues" ──reach (iroh)──▶ your server
                                               runs a normal chat turn
                                               (Standard slot, all chat tools)
                                               returns the reply text
```

1. **Session.** The phone asks your server for a voice session
   (`POST /api/voice/session`). Your server asks `api.virtues.com` for a
   single-use realtime token for the Voice slot's model, with zero retention
   pinned, and returns the token, the WebSocket URL, the instructions, the
   two tool definitions and a new chat id. This is the dictation token's
   road with a different route kind.
2. **Talk.** The phone streams microphone audio from the recorder's
   existing input tap, the way iOS dictation reads it today
   (`Dictation.swift`, `setDictationSink`), and plays the model's audio as it
   arrives. The model's own turn detection decides when you have finished.
3. **Work.** For anything that needs your data or changes something, the
   model calls `ask_virtues` with the request. The phone sends it to your
   server over reach. Your server runs an ordinary chat turn in the session's
   chat, with the Standard slot model and the chat's full tool list, and
   returns the reply text. The model says the answer back in a sentence or
   two.
4. **Record.** Your words and the replies are written to the chat as they
   happen, so the chat looks like a typed one, with the same tool results,
   tasks and charts.
5. **End.** The session ends after a quiet stretch, when you say you are
   done (the model calls `end_session`), when you tap End, or at a cap. A
   short sound marks the end.

### Why the model gets one tool

The voice model gets two tools: `ask_virtues(request)` and `end_session()`.
It does not get `create_task`, `sql_query` or the rest of the chat's tools.

- The chat agent already does everything the owner listed, with its prompt,
  its skills, its spend ceiling and its tool budget. Giving the voice model
  a second copy of the tool list means two prompts and two tool lists to
  keep in step, which the repo's "one way to do a thing" rule rules out.
- The voice model never reads your records. It sees only what you say and
  what `ask_virtues` returns. That keeps what reaches xAI small and easy to
  write down.
- The cost is latency: a chat turn with a tool call takes seconds (gap 6).
  The model says a short line before it calls ("On it", "Let me look"), so
  the wait is not silent. If one tool proves too slow in daily use, a single
  fast tool can be added after measuring it.

### What the voice model is told

Your server writes the instructions for each session in the order the voice
model's vendor asks for, as `##` sections in the second person:

- **Role & Persona.** The assistant's name, that the owner is talking out
  loud, the persona half of the `voice` skill, the owner's style notes
  (`app_assistant_profile.style_notes`), and the date, time and time zone.
- **Objective.** Help by talking; `ask_virtues` is how it looks something up
  or makes a change.
- **Conversation Flow.** When to call `ask_virtues` (anything about the
  owner's life, records, tasks, calendar, the web, or any change), one short
  varied line before the call, one call per request, the request written in
  the first person, what to do with `reply` and `notes`, one short question
  when a request is unclear, and when to call `end_session`.
- **Guardrails.** Say only what `ask_virtues` returned about the owner's
  life, say so when it found nothing, and never read the notes out or
  mention the tool.
- **Voice & Communication Style.** The style half of the `voice` skill,
  last, where the model weighs it most.

No records, people, places or summaries go into the instructions.

### The `voice` skill

`skills/voice/SKILL.md` is a shipped skill with a prompt and nothing to run.
It holds who the assistant is when it speaks and how it talks: one or two
short sentences a turn, the answer first, spoken words only, "you" and never
the owner's name. Its file says `trigger: never`, so nothing starts it: it
has no Run now, no schedule, no message box and no switch. It is listed
under Skills, and its page is the text, with Save and a way back to the
version that ships. The assistant can change it when asked in chat.
An edit is kept in the skill's override, as for any shipped skill, and takes
effect in the next session.

Everything the session depends on stays in the server's code: the tool
rules, the first-person request, `end_session` and the guardrails. An edit
to the skill cannot remove them.

The skill's text is split at its `## Voice` heading. What comes before is
the persona and what follows is the style. A text without that heading is
all persona.

### What `ask_virtues` returns

The chat turn writes its answer for the page, and a voice model reads out
what a tool hands it. So a finished turn goes back as two fields:

- `reply`: one or two sentences to say, about 30 words. A Lite-slot call
  writes them from the request, the written answer and the skill's style
  lines. A written answer of 200 characters or fewer on one line is the
  `reply` as it is, with no call.
- `notes`: the written answer, up to 4,000 characters, for follow-up
  questions. The model is told never to read it out.

If the Lite call fails or takes more than eight seconds, `reply` is empty
and the model says the one thing in `notes` that answers the question. The
written answer in the chat is unchanged. A reply that arrives after the
session ended becomes a notice showing `reply`.

### "Find out and let me know"

`ask_virtues` waits for the chat turn up to a limit (proposed 20 seconds).

- If the turn finishes in time, the reply goes back to the model, which says
  it.
- If not, it returns "still working". The model says something like "I'll
  let you know", and the turn keeps running on your server.
- When the turn finishes while the session is still open, the phone hands
  the reply to the model as a new item, and the model says it.
- When the session has ended, your server sends one notification ("Done:
  found three flights under your budget") that opens the chat. This uses the
  Apple push road built on 2026-12-08.

Today a turn nobody watches is cancelled after five minutes
(`api/live_turn.rs`, `UNATTENDED_CAP`). A turn started from voice must count
as watched until it finishes, or "let me know" would quietly stop (gap 7).

## After "Hey Virtues" on the iPhone

With talk back on, the wake goes like this:

1. The phone hears "Hey Virtues" (`WakePhrase.swift`), taps and buzzes as
   it does today, and keeps the audio from the wake onward in memory.
2. It asks your server for a session at once. Connecting takes a moment
   (gap 5).
3. **If you pause** after the name (about 0.6 seconds of quiet), the phone
   plays a greeting right away from clips it already has (see "Greetings").
   The session connects while the greeting plays.
4. **If you keep talking** ("Hey Virtues, add oat milk"), there is no
   greeting. The audio in memory is sent when the session opens, and the
   model answers the request.
5. The conversation continues until it ends (step 5 above).
6. The recording chunk is still cut and uploaded as it is today. A chunk a
   conversation ran in is marked `voice`, the mark is copied to its
   transcript, and `skills/spoken-requests` skips that transcript, so the
   request is not acted on twice. The whole chunk is skipped, up to five
   minutes, and not only the conversation's span (gap 8).

With talk back off, nothing changes from today's silent path.

### Greetings

A greeting has to start the moment you pause, before any network round
trip, so it cannot come from the model live.

- Your server writes a set of short greetings (proposed: ten, two to five
  words each) from the assistant's name and the style notes, with the Lite
  model. Examples for a warm, casual style: "Hey, what's up?", "I'm here.",
  "Yes?", "Go ahead.", "What can I do?"
- It renders each one to audio in the session's voice with the gateway's
  text-to-speech, and stores the clips. The phone downloads them and keeps
  them on the device.
- The set is rewritten when the name, the style notes or the voice changes.
- The phone picks one at random, avoiding the last two it played.
- If the clips are missing, the phone plays the tap only and the model
  greets when the session opens.

The greeting has to sound like the voice that answers next. Whether the
gateway's text-to-speech has the same voices as Grok Voice 3.0 is not known
(gap 4). If it does not, the greetings are recorded once from the realtime
model itself and stored the same way.

Greetings never mention time since you last talked, a missed day, a streak
or anything you have not done. A greeting has no content beyond being
ready.

### False wakes

The wake model false-wakes now and then while listening all day
(`experiments/train-wake-word/findings.md` in virtues-labs has the measured rate).
Today that costs a buzz. With talk back on, a false wake followed by a
pause would make the phone speak to nobody. Before greeting, the phone
checks the two seconds around the wake with Apple's on-device recognizer
(already used for dictation, `requiresOnDeviceRecognition`). If it heard
three words or more with nothing like the name among them, the phone
buzzes as today and says nothing. Requiring it to hear "Virtues" dropped
too many real wakes from a locked phone (see the changes on 2026-12-10). The measured rate of spoken false greetings decides whether
this is enough (gap 9).

A false wake that passes this check opens a session, and a session sends
the room's sound to the voice model. So a session a wake opened ends early
when nobody says a word in it (`session.ts`): after 8 quiet seconds, with
no check-in and no goodbye, and the phone plays its close sound. A sound
that may be speech gets 20 seconds to become words, and the session ends
30 seconds after it opened in any case. Your first words, or a request the
model heard, give the session the usual limits. Two cases this does not
cover: a room where someone else is talking, whose words count as yours,
and a noise the voice model's transcription turns into a word.

## In the chat

- **iPhone:** a voice button in the chat composer starts a session in the
  open chat. The words appear in the chat as they are spoken, and a bar
  above the composer shows "Listening", "Thinking" or "Speaking" with an End
  button. This uses the same native session as the wake path, so the
  foreground path is built and tested first.
- **Mac and browser:** the same session over a browser WebSocket, as
  browser dictation does today (`apps/web/src/lib/dictation/browser.ts`).
  This comes later (slice 7).

A voice session started from the composer writes into that chat. One
started from the wake word starts a new chat (decision 3).

## What slice 0 found

Measured on 2026-12-09, first from a Mac with invented test requests made by
the Mac's own text-to-speech, then on the owner's iPhone in the Hey Ada test
app with a stand-in `ask_virtues` that returned the same line for every
request. The test code is outside the repo.

### On the phone

- **Locked, from the wake word.** With the phone locked, "Hey Ada" started a
  session, the greeting played while the recorder kept recording, and the
  conversation and tool calls carried on with the phone locked. From the
  wake to the first word of the greeting: 1.6 seconds, with the token fetched
  from a test server over Tailscale. A first run in the foreground right
  after install took 3.0 seconds.
- **Echo cancellation cannot be used.** Turning on voice processing
  (`setVoiceProcessingEnabled`) worked without an error in the foreground, and
  the session survived the mic restart it causes, but it took the owner's
  AirPods off the audio route. The voice processing unit takes over the route,
  which an all-day recorder that shares the phone with the person's music
  cannot allow. Switching it on from the background was not tried, and is no
  longer needed.
- **Echo on the speaker.** With the mic muted while the assistant spoke, the
  assistant never heard itself. Leaving the mic open on the speaker was not
  tested.
- **Made-up answers.** When the stand-in tool said only "Done", the model
  invented an answer to a question about the owner's day. The real
  `ask_virtues` has to return the answer every time, including "I found
  nothing", and the instructions say to speak only what it returned.

### From the Mac

- **The wire.** The phone mints at
  `POST /v1/realtime/client-secrets` with the zero-retention pin, which
  this model accepts, and opens
  `wss://ai-gateway.vercel.sh/v4/ai/realtime-model?ai-model-id=<model>` with
  the `ai-gateway-realtime.v1` and `ai-gateway-auth.<token>` subprotocols.
  The events are the AI SDK's normalized realtime protocol
  (`RealtimeModelV4ClientEvent` and `RealtimeModelV4ServerEvent` in
  `@ai-sdk/provider`): `session-update` carries the instructions, voice,
  tools, audio formats and turn detection; the model's tool call arrives as
  `function-call-arguments-done`; the result goes back as a
  `function-call-output` item followed by `response-create`.
- **Tool calls.** With the instructions above, the model said a short line
  ("Adding oat milk and setting a reminder") and called `ask_virtues` in the
  same response, with the request written out in full. It started speaking
  the answer about half a second after the tool result was sent.
- **Two calls at once.** In one run of four the model split one spoken
  request into two `ask_virtues` calls in the same response. Your server
  runs one turn per chat at a time (`api/live_turn.rs`), so the phone has to
  queue the calls or join them into one turn (gap 15).
- **Billing.** Audio appends are not counted as client messages: the same
  session cost about the same sent in 20 ms or 500 ms chunks. Larger chunks
  only made the answer later. The phone should send 20 to 40 ms chunks.
- **Voices.** Grok Voice 3.0 and `spacexai/grok-tts` accept the same six
  voice names, and `grok-tts` is also zero retention on every route. Whether
  each name sounds the same in both is for the owner to judge by ear. An
  unknown voice name falls back to the default voice without an error, so
  the server checks a name against the list before using it.
- **Closing.** The gateway does not translate the `session-close` event.
  The phone closes the socket.
- **Time to the first word from the Mac.** Minting took about a quarter to
  a third of a second, the socket opened in about the same, and the session
  was ready under a second later. A live greeting started 1.1 to 1.3
  seconds after the start in five of six runs. The phone adds the hop to
  your server and the hop to `api.virtues.com` before the mint, so the
  pre-rendered greeting is still needed to answer the moment you pause.

## What slice 1 built

Built on 2026-12-09, uncommitted.

- `ModelSlot::Voice` in `crates/virtues-registry/src/models.rs`, defaulting
  to `spacexai/grok-voice-3.0`, pinned to that default on every box like
  Dictation (`model_for_slot`), and never sent to a BYO endpoint.
- `services/virtues-api/src/routes/client_secret.rs`: the one mint helper
  (gap 12). Dictation now uses it.
- `POST /v1/voice/token` on `api.virtues.com`
  (`services/virtues-api/src/routes/voice.rs`). It refuses a model the
  catalog does not list as `type: realtime` with the `websocket-realtime`
  and `tool-use` tags and `zdr: all`, and charges each token as 120 seconds
  of session and 10 client messages at the model's listed rates (decision 8,
  still proposed).
- `POST /api/voice/session` on your server (`virtues-core/src/api/voice.rs`),
  API version 26. It returns the token, address, voice, instructions, the
  two tools and a new chat id. The chat row is made by the first
  `ask_virtues` turn (slice 2), so a session where nothing is asked leaves no
  empty chat. `api::stream_token` is the request both it and dictation make.

The instructions from `voice.rs`, sent through the slice 0 probe to the live
model with synthetic speech and made-up tool results:

| Request | `ask_virtues` returned | The model said |
|---|---|---|
| "What's on my calendar tomorrow morning?" | nothing on the calendar | "Tomorrow morning is wide open." |
| same | an empty reply | "I didn't get anything back on that. Want me to try again?" |
| same | an error | "That didn't go through. Want me to try again?" |
| same | still working | "Still working on it. I'll let you know when it lands." |
| a reminder and the weather in one breath | both done | one call with both; "Reminder's set for nine..." |

It no longer invents an answer when the tool returns nothing, and it sent
two requests in one call (gap 15). It wrote the date into the request
("Thursday, December 10, 2026"), and it wrote the request in the third
person ("Remind Nick to...") although the instructions ask for the owner's
own words; slice 2 checks that the chat agent reads it right. A pinned token
without a route kind was refused at the handshake by `openai/gpt-realtime-2`,
which retains, so the pin holds for voice tokens as it does for dictation.
The session was ready 1.0 to 1.6 seconds after the mint started. The legs
through your server and `api.virtues.com` are not measured: the voice route
on `api.virtues.com` is not deployed.

## What slice 2 built

Built on 2026-12-09, uncommitted. In `virtues-core/src/api/voice.rs` unless
named.

- `chat::start_turn`: the part of `POST /api/chat` that stores the message,
  builds the request and starts the turn, split out so the browser and
  `ask_virtues` start turns through the same code.
- `POST /api/voice/ask` runs the request as a turn in the session's chat, in
  the ordinary chat mode, and waits up to 20 seconds. It answers
  `{ status, reply }`: `done` with the reply (cut at 4,000 characters, with
  "The rest is in the chat."), `working` with "Still working on it. The
  answer will be in the chat.", or `failed` with a sentence the model can
  say, such as when a turn is already running in the chat.
- A voice turn counts as watched until it ends (gap 7). The request holds a
  watcher on the turn, so `UNATTENDED_CAP` does not stop it. The chat
  agent's own step and spending limits still apply.
- `POST /api/voice/wait`: after `working`, the device holds this while the
  session is open. It answers `done` when the turn ends, or `working` after
  25 seconds, and the device asks again.
- When a turn ends with no wait held, and none arrives within 5 seconds, the
  reply goes on the notice list as a new kind, `answer` ("Your answer is
  ready", the start of the reply, opening the chat), for a day
  (`api/notices.rs`). Phones get it through Apple push like any notice. The
  list of answers is kept in memory: a restart also ends the turn that would
  have made one. A turn still running after an hour makes no notice.
- The owner's message in the chat is what you said, with the voice
  model's request beside it (gap 11, built 2026-12-09).

Measured on the dev server on 2026-12-09, with invented requests sent
straight to the routes (gap 6): adding a reminder took 6.3 seconds, a task
lookup 6.0 seconds, and web lookups 7 to 20 seconds, so most requests
finish inside the 20-second wait. Two fixes came out of it:

- A request written in the third person ("Remind Nick to buy oat milk")
  made the chat agent treat Nick as someone else, and the reminder was
  about them. The instructions now ask for the first person ("Remind me
  to..."), and the probe's requests came back that way.
- Replies carry markdown links, including the chat's internal tool links.
  `ask_virtues` reduces each link to its text before the voice model gets
  it.
- A turn's stored text joins everything it wrote, including the lines it
  writes between tool calls ("Let me pull the rest of the list"). The voice
  model and the notice get only the text after the last tool call.

A request that ran past 20 seconds answered "still working", and with no
wait held its notice appeared about 10 seconds after the turn ended.

## What slices 3, 5 and 7 built

Built in parallel on 2026-12-09 against one contract,
`apps/web/src/lib/voice/transport.ts`. `session.ts` asks your server for a
session, sends the voice model's tool calls to `/api/voice/ask` and
`/wait`, and keeps the state the composer shows. A transport moves the
audio: `browser.ts` (Web Audio and a browser WebSocket) on the Mac and in a
browser, `native.ts` and `VoiceSession.swift` on the iPhone. A session
started from the composer talks in the open chat (`chat_id` on
`POST /api/voice/session`).

- **The session.** Slice 7 first showed the session inside the composer;
  live mode replaced that ("Live mode, as built on 2026-12-09"). Silence
  does not end a session while a "still working" reply is pending, and a
  reply that lands after "still working" is spoken when it arrives.
- **Speaking a late reply.** `tell()` sends one `response-create` whose
  instructions carry the text. That frame worked live; a user-side item
  was not tried.
- **Checked live from the browser pane** with a silent microphone stream:
  the session opened, `ask_virtues` ran a real turn on the dev server and
  the model spoke its reply, and the 8-second limit closed the session.
  Not checked: a real microphone, the Mac app's microphone permission, and
  the 10-minute limit outside unit tests.
- **Checked end to end on the rebuilt dev server**, with a spoken request
  made by macOS `say` fed in place of the microphone: "What tasks do I
  have open right now?" appeared in the open chat as your message, the
  reply (a 21-row table) streamed in 5 seconds later, and the voice said
  "Let me check your open tasks" before the call and gave a five-sentence
  gist ending "The rest of the detail is in the chat" about 8 seconds
  after the request. The session then ended on the silence limit.
  Greetings: the first request wrote and rendered ten lines in 3.3 seconds
  (Lite wrote them; the fixed lines were not needed), and the next one
  took 4 ms.
- **The iPhone.** `VoiceSession.swift` reads the recorder's tap (or a small
  engine of its own when the recorder is off), plays on the recorder's
  engine, holds the mic back while the assistant speaks on the speaker,
  and lets you talk over it on headphones. It builds for the simulator and
  a device, and the shell's command surface is 27; it has not run yet. The
  voice button shows only on an app with surface 27.
- **Greetings.** `GET /api/voice/greetings?voice=Ara` writes about ten
  lines with one Lite call from the assistant's name and style notes
  (fixed lines if that fails), drops lines with digits or words tied to
  time or a lapse ("back", "again", "missed", "streak"), renders each
  through `POST /v1/voice/speech` on `api.virtues.com`, and keeps the clips
  under `greetings/<voice>/` in the state root. The set's version is a hash
  of the speech model, voice, name and style notes, and it is rewritten the
  next time a phone asks after one changes. A new `Speech` slot names the
  model. The gateway rendered a one-second MP3 in about half a second, and
  refused `openai/tts-1` with zero retention pinned. The phone downloads
  and plays them (slice 4).

## What slice 4 built

Written 2026-12-09. Command surface 28.

- **The switch.** "Answer out loud" under "Listen for \"Hey Virtues\"" in the
  phone's recording settings, on by default (decision 4). The first page to
  listen for wakes asks for speech recognition and copies the greetings to
  the phone.
- **The hand-over** (`WakeTalk.swift`). On a wake, Apple's on-device
  recognizer reads the two seconds before it and must hear "Virtues" (gap 9).
  The phone then sends `{type: "wake", id}` on the channel the page
  registered (`wake_listen`). The page claims it (`wake_claim`) and opens a
  session in a new chat (`voice/wake.ts`). A wake the page does not claim
  within a second stays on the silent path: buzz, cut, upload.
- **Audio from the wake on** is kept in memory, up to ten seconds, and
  `VoiceSession` sends it first when the session opens. Audio under a
  greeting played on the speaker is left out.
- **Greetings.** The page copies your server's clips to the phone
  (`set_greetings`, stored under Application Support) when the stored
  version differs. The phone plays one, never one of the last two, after
  0.4 seconds of quiet after the tap fades (about 0.8 seconds after the wake), once the page has claimed it.
  Speech above -38 dBFS after the name means no greeting.
- **The span** (gap 8). A claimed wake is not cut and uploaded as a spoken
  request, and every chunk a voice session ran in carries `voice: true`,
  which `ios-ingest` copies into the stream row's metadata.
  `skills/spoken-requests` does not read it yet.

What is not built: a native session request over reach (gap 10), so a
locked phone whose web view is asleep keeps the silent path.

### Changes on 2026-12-10

Command surface 29. A wake with the app in the background played a greeting
and then nothing happened, a quick answer to a greeting could be lost, and a
session that failed to start was silent. The phone's log showed the first:
a backgrounded page claims the wake within the second, and its request to
your server then gets no answer until the app is opened. Two things are
behind that. The reach plugin parks its endpoint between uploads while the
app is in the background, so the loopback the page talks to has no
connection behind it. And iOS suspends the web view's processes soon after
the app leaves the screen: a message from the app wakes the page only while
its handler runs.

Built and compiled for the simulator:

- **The page is kept running for a wake and for a session.** `PageAwake`
  keeps one call into the page waiting for its answer, which is what makes
  WebKit keep the page's processes running in the background. `WakeTalk`
  holds it from the wake until a session opens or the wake is let go, and
  `VoiceSession` holds it for the whole session, since the page answers the
  assistant's requests. The phone's log showed the page's timers running
  on a locked phone with this in place.
- **The app sends a session's requests itself.** The page hands
  `/voice/session`, `/voice/ask`, `/voice/wait`, `/voice/steps` and
  `/voice/transcript` to the app (`voice_request` in
  `src-tauri/src/lib.rs`, `postViaPhone` in `voice/native.ts`), which sends
  them over its own connection to your server. The session request's
  status and time go to the phone's log.
- **The endpoint comes up at the wake and stays up for the session.**
  `WakeTalk` calls `virtues_reach_warm` when the phrase is heard, so the
  dial runs while the on-device check does. `voice_request` builds the
  connection if it is still parked, and each request holds the endpoint for
  three minutes (`hold_endpoint` in the reach plugin). The transcript
  request lets it park again.
- **A wake that got no greeting is not left silent.** When the level after
  the name looks like talking, no greeting plays, and room noise can look
  like that. If your server hears nobody for two seconds after the session
  is ready, the greeting plays then (`WakeTalk.nobodySpoke`).
- **The on-device check drops a wake only for other speech.** The
  recognizer gets about two seconds of audio holding a rare word. On a
  locked phone lying away from the speaker it wrote a similar-sounding
  common word, or nothing, for about a quarter of real wakes, and each of
  those was dropped. The check now drops a wake only when the transcript is
  three words or more and none of it sounds like the name
  (`WakeTalk.endsLikeVirtues`, `otherSpeechWords`). A short transcript, an
  empty one and a recognizer that does not answer in time all let the wake
  go ahead. The log line says how each wake passed, so false greetings can
  be counted (gap 9).
- **In the background the greeting waits for the session.** With the app
  open, the greeting plays once the page has claimed the wake, as before.
  In the background it plays when the session opens (`takePreroll`).
- **A wake no session takes goes back to the silent path.** The request is
  held until a session opens, not until the page claims. After 6 seconds
  with no session, the wake is let go and the request is cut and uploaded
  as a spoken request. The page gives up on its own session request after 4
  seconds (`WAKE_SESSION_MS`) without an error message, so a page that wakes
  up minutes later does not open a microphone nobody expects.
- **The microphone opens when the greeting's sound ends.** The gate used the
  clip's file length plus 0.3 seconds. The clips end in 0.2 to 0.5 seconds
  of silence, so the microphone stayed shut for up to 0.8 seconds after the
  last word. `WakeTalk` now finds the last sample above -40 dBFS in each
  clip and opens the microphone 0.2 seconds after it.
- **The speaker is wired in when the assistant first speaks.** Putting the
  player on the recorder's engine moves the recorder to a new engine, and
  the microphone delivers nothing while that happens. That used to happen
  when the session opened, which is often while you answer the greeting.
  The session now reads the recorder's tap from the start and attaches the
  player on the first audio from the model (`VoiceSession.play`).
- **The close sound.** `VoiceCue.swift` plays two falling notes in the
  voice of cuelume's Press theme, rendered with cuelume from our own recipe
  (`WakeWord/close.wav`), when a session ends for any reason, a failed start
  included. A wake that led you to expect a voice, by a greeting or by the
  app being open, and got no session ends with it too. The page closes a
  transport it never opened (`session.ts`), which reaches `WakeTalk.gaveUp`.
  On surface 29 the page leaves its own mic-off cue out on the phone.

- **A request made out loud is read back before it sends or deletes.** A
  voice turn is marked `spoken` (`ChatRequest`, `ToolContext`). In one,
  `send_imessage` and a connected service's deleting tools run only when
  an earlier turn of the same chat asked for the same thing
  (`tools/spoken_yes.rs`). The first call is refused with a sentence telling
  the chat model to say what it would do and ask. Your yes arrives as the
  next turn and the same call runs. The words reach the chat through speech
  recognition, and a session the wake phrase opened may hold anyone in the
  room, with nobody looking at the chat's undo card. Everything else a voice
  turn does can be undone in the app and runs as before.
- **Spoken requests skip a recording a conversation ran in.** The phone
  already marked the chunk and your server stored the mark; nothing read
  it. Transcription now copies it to the transcript row and the
  spoken-requests gate leaves that row out. A session still running when a
  chunk is cut marks the next chunk too.
- **The phrase does nothing during a session.** `WakePhrase` used to tap,
  buzz and cut a spoken request when it heard the phrase mid-session, the
  assistant's own voice from the speaker included.
- **One wake at a time.** The phrase said again while the first wake is
  being handed over no longer starts over and drops the audio kept so far.
- **A wake survives a page that iOS shut down.** On a phone locked for
  about an hour the page's process is gone, Tauri loads it again, and the
  first wake found nobody listening. The page now has three seconds to
  claim a wake, a page that starts listening during a wake is told about
  it (`WakeTalk.listen`), and the wake event says how long the page has to
  get a session (`ms`), which the page uses as its limit. Not yet seen on a
  phone: whether a reloaded page is ready inside the six seconds.
- **The hidden reload waits for a voice session.** The app reloads itself
  while hidden to take up a new UI (`quietReload.ts`). A locked phone is
  hidden for a whole conversation, so an open session now counts as
  something a reload would lose.
- **A wake nobody follows ends in 8 seconds.** Before this, a false wake
  kept the microphone going to the voice model for about 50 seconds: 30
  quiet, the check-in, 15 more, and the goodbye. The rule and its limits
  are under "False wakes". The page keeps this clock, so it holds only
  while the page runs (gap 10).

Not changed: after the assistant speaks during a session, the microphone
still stays shut for 0.3 seconds on the speaker. A live conversation from
the background still depends on the page being awake to run the session's
rules. If `PageAwake` does not hold up over a long conversation, those
rules move into the app (gap 10).

## Live mode, as built on 2026-12-09

The owner picked the design on the canvas
(https://claude.ai/artifact/HEixcpWBjimphmg5kWaHqW): a loose cloud of dots,
two buttons in the composer (dictate and a seven-dot voice mark), and the
voice mark opens live mode and nothing else, with no session state inside
the composer. Built for the Mac and the browser:

- `LiveMode.svelte` over the chat, with `DotCloud` drawn on a canvas from
  the real mic and playback levels: it swells with your voice, gathers into
  a lit line with one ring per step (`POST /api/voice/steps` reads the
  running turn's tool calls, worded with the chat's own tool labels),
  follows its voice in ochre and rose, and falls into a row when the
  session ends. Captions stream the assistant's words; yours arrive whole
  when you stop, because the gateway sends no input transcription deltas.
- A session follows you around the app. Away from its chat, `MiniLive`
  shows a small cloud, one caption line and End above every page; clicking
  it reopens the chat. The voice model gets a `Looking at:` line naming
  what is open, and a request made on a page carries the page to the turn.
- After 30 quiet seconds the assistant asks whether you are still there;
  15 more and it says goodbye and the session ends. Your code keeps the
  clock and the model only says the line. Speech resets it, a request in
  flight holds it, and the 10-minute limit stays. The session keeps running
  with the phone locked; one that ends there leaves the recorder's engine
  running and takes its player off when the app comes back.
- Settings has a voice picker (six voices, a greeting clip as each one's
  sample), stored as `app_assistant_profile.voice` (migration 0177), which
  sessions and greetings use when a request names none.

Not built yet: records lining up as dots (needs a records hint in the
reply), the dot row above spoken turns (needs gap 11), and the iPhone's
mute, levels and `Looking at` updates.

## Decisions needed

Each has a proposed answer.

1. **A Voice slot.** Add `ModelSlot::Voice`, a system slot like Dictation,
   defaulting to `spacexai/grok-voice-3.0`. `api.virtues.com` refuses a
   model without the gateway's `websocket-realtime` and `tool-use` tags or
   one that is not `zdr: all`. Proposed: yes.
2. **One tool or many.** The voice model gets `ask_virtues` and
   `end_session` only, and the chat agent does the work. Proposed: yes; add
   a direct tool only after a measured need.
3. **Which chat a wake session writes into.** Proposed: a new chat each
   time, titled by your server like any chat. Alternative: continue the
   last voice chat if it is under ten minutes old.
4. **Talk back on by default?** Decided 2026-12-09: on by default, with a
   switch, "Answer out loud", to turn it off. The owner: "On by default".
5. **Speaker or headphones.** Proposed: answer on whatever the phone is
   playing to, the speaker included, with a second switch, "Only through
   headphones", for people who use the phone in shared spaces.
6. **The voice.** Proposed: a voice picker in Settings with a sample of
   each, defaulting to one chosen by the owner.
7. **Limits.** After 30 seconds with no speech from either side the
   assistant asks whether you are still there, and after 15 more it says
   goodbye and the session ends (8 seconds was too short once a session
   followed you between pages and kept running with the phone locked). It
   ends at 10 minutes in any case. A session a wake opened has shorter
   limits until you say a word in it ("False wakes").
8. **Billing.** The gateway charges by session length and by client
   message. Proposed: `api.virtues.com` charges a fixed block of seconds per
   token, as dictation does, and the phone fetches a new token for each
   block of a long session. Needs the measurements in gap 2 first.
9. **Barge-in.** Proposed: you can interrupt the assistant with headphones.
   On the speaker the phone stops sending your audio while the assistant
   speaks, so you wait for it to finish. Echo cancellation is ruled out
   (slice 0: it takes AirPods off the route), so this stays unless speaker
   echo with the mic open turns out to be harmless in a test.

## Gaps and open questions

### To find out first (slice 0)

1. **The wire for Grok's tools.** The gateway's docs show realtime tool use
   only through the AI SDK (`gateway.experimental_realtime`) and GPT-Live's
   own endpoint. The phone speaks the protocol from Swift, so the slice
   reads `@ai-sdk/gateway`'s realtime code for the URL, the session start
   event, the tool call and tool result events, and whether the model can
   speak while a call is running.
2. **What a client message is.** The gateway lists a charge per client
   message for this model. If every audio append counts, sending audio in
   small chunks multiplies the cost. Measure what counts, then size the
   chunks.
3. **Echo from the background.** Partly answered by slice 0: playback from
   the background while recording works, and voice processing is ruled out
   because it takes AirPods off the route. Still open: whether the speaker's
   echo with the mic open confuses the model, and whether the person's music
   should duck while the assistant speaks.
4. **Matching voices.** Whether `spacexai/grok-tts` has the same voices as
   Grok Voice 3.0.
5. **Time to the first word.** Phone to your server over reach, your server
   to `api.virtues.com`, the token from the gateway, then the WebSocket.
   Measure each leg. The greeting covers about a second.

### To build

6. **Chat turn latency.** How long a Standard slot turn with one tool call
   takes from `ask_virtues` to the reply text. Measure on a server. If it is
   too slow, the options are a faster slot for voice turns or a direct
   `create_task` tool.
7. **Turns that outlive the session.** Built in slice 2: a voice turn
   counts as watched until it finishes, and its reply becomes an `answer`
   notice when no session is waiting for it.
8. **The same request twice.** The recorder keeps recording during a
   conversation, and the chunk then holds both sides of it. Built
   2026-12-10 for the whole chunk: it is marked, and
   `skills/spoken-requests` skips its transcript. Still to do: mark the
   conversation's span, so a request said outside the conversation in the
   same chunk is still read, and have transcription label the assistant's
   voice so the day page does not quote it as yours.
9. **False greetings.** Count spoken false greetings per hour of ordinary
   audio with the on-device check in place. Talk back is on by default
   (decision 4), so a high rate means tightening the check.
10. **Native requests to your server.** Reach exposes no request and reply
    call to Swift today (`apps/web/plugins/reach/src/ffi.rs` has enqueue,
    drain, push address and notices). The wake path runs with the web view
    asleep, so the session request and `ask_virtues` need a native call over
    reach.
11. **Transcripts in the chat.** Built 2026-12-09. Your words come from
    the model's input transcription, whose accuracy is not measured. When
    `ask_virtues` runs, the chat row shows what you said, with the voice
    model's request and the lines that led up to it in a `voice` part; the
    chat agent gets your words and the request. When the session ends, what
    was said after its last request goes under that reply
    (`POST /api/voice/transcript`), or into a row of its own when the
    session made no request and you said something. The thread shows the
    lines collapsed under "Said out loud".
12. **One mint helper.** Done in slice 1
    (`services/virtues-api/src/routes/client_secret.rs`).
13. **The Lock Screen.** A Live Activity for an open session (Listening,
    Thinking, Speaking, End) on the Lock Screen and in the Dynamic Island.
14. **Privacy boundary.** A row in `agents/build/privacy-boundary.md` before
    anything ships: the audio from the phone to the gateway and xAI with
    zero retention pinned, the instructions (name, style notes, date and
    time), each `ask_virtues` request and reply, and the greetings sent for
    text-to-speech. The manual describes it once it ships.
15. **Parallel tool calls.** The model can call `ask_virtues` twice in one
    response. The phone queues a second call until the first returns, or
    sends both requests as one turn. Telling the model to make one call per
    request is worth trying first. Slice 1's instructions say so, and the
    probe sent a two-part request as one call. Keep the queue on the phone
    in case it happens anyway.

## What each persona gets

- **Narrative seeker.** Answers about their life in words, spoken and kept
  in the chat. The style notes set how the assistant speaks.
- **Quantified self.** Can ask for numbers by voice. A chart lands in the
  chat, and the assistant says one figure and "it's in the chat". Voice
  does not replace the chart.
- **Tech prosumer.** A wake word that answers in under a second, a
  greeting in the assistant's own voice, and a Lock Screen activity. This is
  the most demo-friendly feature in the plan.
- **Recovery.** A spoken "how am I doing" goes through the same chat agent
  and its rules. Greetings never comment on gaps or lapses, and nothing in
  voice counts days or nags.
- **Data sovereign.** One written list of what leaves: audio to xAI through
  the gateway with zero retention pinned, and the voice model never reads
  records. The rest stays on their server. Nothing on screen marks it.

## Slices

0. **Spike, outside the repo.** Reuse the Hey Ada spike app
   (`~/research/ada-wake-spike`). Connect to Grok Voice 3.0 through the
   gateway with a dev token and answer gaps 1 to 5 on a phone, including
   echo and playback with the app in the background. Ran on 2026-12-09
   ("What slice 0 found"). Left: speaker echo with the mic open, ducking,
   and the legs through your server and `api.virtues.com`, which slice 1
   measures.
1. **Voice slot and session.** Built 2026-12-09 ("What slice 1 built").
   `ModelSlot::Voice`, the token route on
   `api.virtues.com` with the shared mint helper (gap 12), and
   `POST /api/voice/session` on your server returning the token, URL,
   instructions, tools and chat id.
2. **`ask_virtues` on your server.** Built 2026-12-09 ("What slice 2
   built"), except the transcript of what you said (gap 11), which moves to
   slice 3. `POST /api/voice/ask` runs a chat turn
   in the session's chat through the live-turn machinery, waits up to the
   limit, and handles turns that outlive the session (gap 7). Transcript rows
   for each spoken turn.
3. **Talk in the chat on the iPhone.** Written 2026-12-09, not yet run on
   a phone ("What slices 3, 5 and 7 built"). `VoiceSession.swift` in the audio
   plugin, reading the recorder's tap like dictation, the native call over
   reach (gap 10), the composer button and the status bar. In the
   foreground only.
4. **Talk back after "Hey Virtues".** Written 2026-12-09 ("What slice 4
   built"). Left: `spoken-requests` skipping chunks marked `voice`, and
   the locked phone (gap 10).
5. **Greetings.** Built 2026-12-09 on your server, `api.virtues.com` and
   the phone (slice 4). Written and rendered on your server, downloaded to the
   phone, and rewritten when the name, style notes or voice change.
6. **Lock Screen and Dynamic Island** (gap 13).
7. **Mac and browser**, over a browser WebSocket. Built 2026-12-09.
8. **Privacy boundary row** (gap 14) before slice 3 ships, and the manual
   page when it is released.
