# The iPhone recorder rests when the room is quiet

Proposed 2026-12-10. Written as a brief for the agent that builds it.

Status on 2026-12-10: slices 1, 2 and 3 are committed on `wave`, and so is
the consent copy from slice 6. Slice 4 has been run once: the gate now skips
no stored chunk that has transcribed words, and the owner has not yet
listened to the sample of cut chunks. Slice 5 is not started. No iOS build
with the gate goes to a phone someone relies on until slice 4 passes in
full.

Before you start, read `CLAUDE.md` at the repo root. Its git rules apply to
every agent in this checkout: work on `wave`, never `git stash`, `git add -A`,
`git switch` or `git restore`, and commit with `make commit` and explicit
paths. Its writing rules apply to every comment and string you add.

## The problem

The recorder treats a quiet room the same as a conversation. All night it
converts, encodes, uploads and runs the wake phrase models on audio that has
nothing in it, so a phone nobody is touching keeps working as hard as it does
during a conversation.

Four things in the code cause it:

1. **The silence test cannot fire.** `rotate()` in
   `apps/web/plugins/audio/ios/Sources/Audio.swift` calls a chunk silent when
   `avgDb < -60 && peakDb < -50`. The built-in microphone's own noise in a
   quiet room measures above -60 dBFS, so a real room never passes the test.
   Every chunk ships as full audio.
2. **Every chunk earns its own connection.** `virtues_enqueue` in
   `apps/web/plugins/reach/src/ffi.rs` nudges the drain for each microphone
   chunk that is not silent. In the background the endpoint is parked between
   drains, so each five-minute chunk costs a new dial to the server: twelve an
   hour, all night. The server then runs its own speech check on each one, and
   sends some of them to the transcription model.
3. **The wake phrase models run on every buffer.** `WakePhrase.feed` runs
   three Core ML models every 80 ms whenever audio is not muted, whether or
   not there is any sound.
4. **A still phone's location fix is due at once.** The still check in
   `LocationProbe.swift` logs one fix about every 15 minutes, and each one is
   queued as due now, so the next drain tick dials for it.

The path for silent chunks already exists and works end to end. A row with
`is_silent: true` and no `audio_data` is accepted by
`skills/ios-ingest/src/microphone.rs`, stored with a NULL `audio_url`, given an
empty transcript by `skills/transcription-resolution` without a model call,
and read by `virtues-core/src/sessionize/audio.rs` as a quiet stretch. The
phone side defers these rows onto a 30-minute grid (`enqueue_deferred`). The
only broken part is deciding which audio is silent.

## The design

The recorder gets two states. The microphone, the audio session, the engine
and the tap stay exactly as they are in both, so nothing here can hit the
rule that iOS refuses to start a microphone in the background.

- **Recording.** Today's behavior: convert to 16 kHz, encode to AAC, feed the
  wake phrase, rotate a chunk every 300 s.
- **Listening.** The tap measures the level of each buffer and keeps the last
  few seconds in memory. It does not convert, encode, write a file or feed
  the wake phrase.

A new type, `SoundGate`, decides which state applies. It is the same shape as
the schedule and place mutes that `process()` already handles ("mute, don't
release"), with one addition: audio from just before the sound is kept.

### How the gate decides

All levels are measured on the raw input buffer, before conversion, in both
states, so a level means the same thing in each.

- **Window.** One tap buffer (about 85 ms at the 4096-frame buffer the tap
  asks for). Its level is the RMS in dBFS.
- **Noise floor.** The 10th percentile of window levels over the last five
  minutes. Keep it as a histogram in 1 dB bins so the percentile is cheap.
  The floor follows the room: when a fan starts, the floor rises with it
  within a few minutes.
- **Active window.** A window at least 6 dB above the floor. At 8 dB the
  replay rested through chunks of faint speech. Under 6 dB the gate stops
  resting, because the level of a steady room moves 3 to 4 dB from one
  window to the next.
- **Recording to listening.** No active window for 30 s. Close the open chunk
  at that point, then listen.
- **Listening to recording.** Two active windows within one second. Open a
  new chunk whose start time is three seconds in the past, write the three
  seconds held in memory through the converter first, then carry on with live
  buffers. The same pre-roll goes to the wake phrase, which needs 1.28 s of
  real audio before its scores count.
- **Loud steady rooms.** If the floor itself is above -45 dBFS (a car, a
  loud fan, a plane), stay in recording. Speech over steady noise may not
  rise 6 dB above it, and losing it is worse than encoding the drive.
- **Fail open.** For the first five minutes of an unbroken run of buffers,
  and on any error, the state is recording. A run starts at a route change,
  at a re-arm, and after any gap of more than two seconds between buffers,
  such as a mute. The five minutes are counted from the run's first buffer.
  They are not read off the spread of the stored levels, because one late
  callback leaves a hole there that woke the recorder five minutes later.

The margin was set by the replay check below. The hold, the pre-roll and
the loud-room limit are still the starting values.

### Things that force recording

The gate must not close a chunk or enter listening while any of these holds:

- a wake request is open (`WakePhrase` has a `requestStart`, or `WakeTalk` is
  collecting or handing over),
- a voice session is active (`VoiceSession.shared.isActive`),
- dictation or another tap sink is attached,
- a schedule or place mute applies (the mute path runs first and wins).

### What the server sees

A listening stretch is reported as a metadata-only row on the existing silent
path: `is_silent: true`, `timestamp_start`, `timestamp_end`,
`duration_seconds`, `average_db_level`, no `audio_data`, and no `muted_by`
(that key means the person chose the silence). One row covers at most 30
minutes, so a killed app loses at most that much of the coverage. The rows go
through `virtues_enqueue` unchanged, which already defers silent rows to the
30-minute grid.

A recorded chunk is uploaded as today, with its audio. The first build of
the gate shipped a closed chunk metadata-only when it had less than 0.5 s of
active windows. The replay showed that rule dropping chunks of faint speech
the gate had woken for, so it was removed. Do not add it back without a
replay that passes.

No wire format changes and no server change. A server on any current release
already accepts these rows.

## Slices

Each slice is one commit on `wave`, and each leaves the app working.

### 1. `SoundGate`, with tests

New file `apps/web/plugins/audio/ios/Sources/SoundGate.swift`. Foundation
only: no AVFoundation, UIKit or Tauri imports, so the same file compiles into
a command-line replay on a Mac. It takes window levels and timestamps and
returns the state and the events (enter listening, leave listening). All
constants are in one place at the top.

Tests feed it synthetic level sequences: steady room tone, a single click, a
two-second burst, a floor that rises, a loud steady floor, the first five
minutes. The plugin's `Package.swift` has no test target today. Add one for
this file, or state in the commit message how the tests run.

Done when: the tests pass and the file has no dependency beyond Foundation.

### 2. The recorder uses the gate

In `Audio.swift`:

- `process()` measures the raw buffer and asks the gate, after the mute check
  and before conversion. In listening it copies the buffer into the pre-roll
  ring and returns. The heartbeat stamps at the top of `process()` still run
  in listening, as they do for a mute, so the watchdog, the gap notice and the
  location plugin's audio-health signal all read "healthy".
- Entering listening closes the chunk with `rotate(restart: false)` and calls
  `WakePhrase.shared.streamBroke()`.
- Leaving listening opens a chunk with a start time three seconds back,
  drains the ring through the converter into the file and into
  `WakePhrase.feed`, and continues. A hardware format change empties the ring.
- Listening stretches are reported with a function modeled on
  `enqueueMarker`, without `muted_by`, capped at 30 minutes a row.
- `rotate()` drops the `avgDb < -60 && peakDb < -50` test. Every chunk the
  gate opened keeps its audio.
- `noteStretch` records listening as kept time. The Control Center strip and
  the stretch census must not show it as muted or as a gap.
- Add the seconds spent listening today to the audio status the Device
  screen reads, and one `diag()` line on each state change, so a shared log
  shows what the gate did.

Done when: on a phone left in a quiet room for an hour, the log shows one
entry to listening, no chunk files are written during it, the server receives
metadata-only rows covering the hour, and a clap produces a chunk that starts
before the clap.

### 3. A still phone's fix waits for the grid

In `virtues_enqueue` (`apps/web/plugins/reach/src/ffi.rs`), a `location`
record whose `raw_data.still` is true is deferred onto the same 30-minute
grid as silent audio rows, through the existing `enqueue_deferred`. A fix
taken while moving stays due at once.

Before changing it, grep the server for anything that reads the newest
location row as a liveness signal with a window shorter than 30 minutes, and
say what you found in the commit message.

Done when: a still, backgrounded phone in a quiet room dials the server about
twice an hour. The radio counters on the Sync card (`radio_stats`) show it.

### 4. Check it against real recordings before it ships

A recorder that skips audio cannot give it back. A server-side guard that
trusted a speech-seconds estimate once emptied real transcripts, and that was
recoverable only because the audio files were still on disk. Here there
would be no file. So the gate is replayed over real audio before any build
reaches a phone that someone relies on.

The owner's server stores continuous recordings from before this change, with
a transcript for each chunk. Build a small macOS command-line tool, outside
this repo, that compiles `SoundGate.swift` from the repo, decodes each stored
chunk in time order, runs the gate over it, and reports for each chunk how
much of it the gate would have recorded. Join that to the transcripts.

The owner will point you at a read-only copy of the recordings. Nothing from
that data goes into this repo: no audio, no transcript text, no counts, no
paths. Report the results to the owner in chat.

Pass when:

- no chunk that has transcribed words is skipped whole,
- the chunks with words that the gate would have cut into are listed for the
  owner, who listens to a sample and agrees nothing was lost,
- the share of overnight time spent listening is reported, so the saving is
  known before the build.

Tune the constants in `SoundGate.swift` until this passes. If no setting
passes, stop and tell the owner; do not ship a gate that loses words.

What the first run found about the method:

- Count words after removing bracket tags and speaker labels. The
  transcriber writes a tag such as `[inaudible]` for a silent chunk, and a
  count that includes it reports silent chunks as lost words.
- The transcriber also writes a short stock sentence for some near-silent
  chunks. The same sentence on many unrelated nights is that, and is not
  speech the gate missed.
- Transcripts carry no word times, so the replay cannot count the words
  inside the part of a chunk the gate cuts. The owner listening to those
  parts is the check for that.
- Apple's built-in sound classifier scores faint speech as no speech, so it
  cannot stand in for the listening.
- Stored 16 kHz AAC levels sit within about 1 dB of raw 48 kHz levels for
  room-like noise, so the stored files are a fair stand-in for the tap.
- A shorter hold rests more and cuts into more chunks, with the margin
  unchanged. It is the next constant to try once the listening is done.

### 5. The wake phrase on the Neural Engine, as a measured test

The owner asked for this. Research on 2026-12-10 found it uncertain: Apple's
documentation recommends `cpuOnly` for work in the background, developer
reports disagree on whether Neural Engine requests run in the background on
the newest iOS, and models this small are often faster on the CPU.

After slice 2 the wake phrase already rests in a quiet room, which is the
larger saving. Then measure: time `push()` in `WakePhrase.swift` over a few
thousand chunks with `.cpuOnly` and with `.cpuAndNeuralEngine`, in the
foreground and with the app in the background, on the owner's phone. Keep the
Neural Engine only if it is faster in the background and predictions keep
arriving there. If a prediction fails under it, fall back to `cpuOnly` for
the rest of the process.

Done when: the numbers are reported to the owner and the faster setting is
the one in the code.

### 6. Copy, manual, record

- Check "How recording works" in
  `apps/web/src/lib/components/mobile/MobileAudioSettings.svelte` and
  `docs/setup/devices/iphone.md`. If either says the phone records
  everything, change it to say the phone keeps a recording when there is
  sound and notes quiet time without keeping audio. The manual publishes from
  `main`, so the manual edit lands with the release that carries the gate.
- When this ships, write `agents/record/` notes on what was built and delete
  this plan.

## How to tell it worked

Every location fix carries the phone's battery level and state
(`metadata.ios_raw` on `data_location_point`), and a still phone logs a fix
about every 15 minutes. Compare the drain per hour over unplugged overnight
hours before and after the build. iOS reports the level in 5% steps, so use
whole nights, and drop any step of more than 5% between two fixes: fixes
that were queued together are sometimes stamped with wrong levels.

The owner's goal is a whole-phone average of 1.5% an hour. This change
removes the encoding, the uploads and the wake phrase work from quiet time.
It does not remove the cost of the open microphone itself, which nobody has
measured apart from the rest. If overnight drain is still high after this
ships, the next thing to measure is the microphone alone.

## Who this is for

- **Narrative seeker, quantified self.** Same day page and same transcripts.
  The night still shows as covered and quiet. The replay check is what
  protects their words.
- **Tech prosumer.** A phone that lasts the day with recording on.
- **Recovery.** No change.
- **Data sovereign.** Less audio leaves the phone. Nothing new is sent.

## Decisions for the owner

1. The hold time before the recorder rests: 30 s proposed. Longer keeps more
   of a slow conversation in one chunk and saves less.
2. Whether a chunk with under half a second of sound should keep its audio.
   Decided 2026-12-10 after the replay: yes, it keeps its audio.
3. Whether quiet rows and still fixes may wait longer than 30 minutes at
   night. Proposed: leave it at 30 until the first numbers are in.

## Not in this plan

- Uploading less often during the day. With the wake phrase handling spoken
  requests at once, routine uploads could wait longer, but that changes how
  soon a conversation reaches the day page and is a separate decision.
- Asking the microphone for 16 kHz. A session that mixes with other audio has
  its preference mostly ignored, and if iOS honored it the person's music
  could change rate.
- The still check's GPS reading every 15 minutes.
- Sending MetricKit's daily reports to the server.
- The Mac recorder.
