# Call audio from the Mac

**Status:** slice 1 (capture to local files) is built, in
`apps/mac-source/Sources/Core/CallAudioMonitor.swift`. Slices 2 to 5 are not
built: nothing uploads the recordings, and Settings has no switch.

The iPhone records the owner's side of a Zoom, Meet, Teams or FaceTime call
and none of the other side, because the far side plays into headphones. The
Mac collector records both sides while a call is running and will send them
to the box through the audio path that already exists. Delete this plan when
it ships; what remains is a record of the capture design and a manual page
about call recording.

## Decisions

- **On by default** (decided 2026-10-26). The macOS permission prompt during
  Setup is where the owner agrees to it, and Settings turns it off. Recording
  a call records other people, and some places require every party to agree,
  so the manual page says so plainly.
- **A fixed list of call apps** (decided 2026-10-26), in
  `apps/mac-source/Policy/CallPolicy.swift`. Any app that opens the mic would
  also catch dictation tools, Siri, Voice Memos and screen recorders. A new
  call app is added in a collector update.
- **Still open:** the wording of the manual page about recording other
  people.

## What the capture does

- **Detecting a call.** A listener on every input device, then a one-second
  poll of which listed app has the input running. Watching only the default
  input missed a call: with AirPods as the default, a browser call used the
  built-in mic. Window titles only label the call.
- **The far side** is a Core Audio process tap on every process of the call
  app, in a private aggregate. A browser tap also hears other tabs; that is
  accepted. Process taps need macOS 14.4.
- **The owner** is the input device the call app uses, which may differ from
  the system default.
- **The files** are two mono 16 kHz `.m4a` files per 300 s chunk, one for
  each side, in the phone's format. They stay in `~/.virtues/call-audio/`
  under a 2 GB cap.
- **One clock.** The mic is the aggregate's main device and the tap is
  drift-compensated to it, so one IOProc delivers both. It worked with Meet
  in Dia. screenpipe found that adding a real device to the aggregate can
  stop Zoom from starting, so Zoom is untested. The fallback is the mic on
  its own, aligned by host time.

## Traps

- **An unanswered or denied prompt looks like a quiet call.** The tap
  delivers zero buffers and every call returns `noErr`. The collector asks
  TCC through the private `TCCAccessPreflight` (`CallAudioPermission.swift`)
  and asks at start (`StartCommand.swift`), never at the start of a call.
- **No `CFBundleIdentifier` in the embedded Info.plist**
  (`apps/mac-source/Support/Info.plist`). With one, TCC keys the binary by id
  and every installed collector loses its path-keyed Full Disk Access and
  Accessibility grants. Screen Recording is not needed.
- **An ad-hoc rebuild asks again**, the cdhash problem `CodeIdentity.swift`
  describes. The shipped collector is Developer ID signed.
- **`tccutil reset` cannot find a bare binary** (OSStatus -10814), so a reset
  path has to send the owner to System Settings.
- **Opening the mic moves AirPods to the call profile** (mono, lower
  quality), so the mic is opened only while a call is detected.
- **The tap's sample rate follows the output route.** AirPods connecting
  mid-call needs the format read again and the tap rebuilt.
- **A tap can go silent mid-session with the IOProc still firing** (Apple
  developer forum thread 825780). Only rebuilding the tap and aggregate fixed
  it. Slice 1 logs a far side that is exactly zero for a whole chunk and
  does not rebuild or report it.
- **Excluding your own process from a global tap on macOS 26** makes Zoom
  retry its mic every 14 s or so (screenpipe). Use per-process taps.
- **`IsRunningInput` means a stream is registered.** An app that keeps the
  mic open all the time looks like a call.

## Getting it to the box (slice 2)

- The Uploader sends each file to `mac_ingest` under a new key, `call_audio`,
  as the record the phone sends on `microphone` (`id`, `audio_data`,
  `audio_format`, `timestamp_start`, `timestamp_end`, `duration_seconds`,
  `average_db_level`) plus `call_id`, `app`, `role` (`owner` or `remote`) and
  `output_route` (headphones or speakers). The two sides of a chunk are two
  rows that share a `call_id` and the same times.
- `mac_ingest` writes `data_audio_recording` with `source_provider = 'mac'`
  and `source_table = 'stream_mac_call_audio'`, with the extra fields in
  `metadata`. No migration is needed.
- `externalize_blobs` and `ingest_one` in `skills/ios-ingest/src/microphone.rs`
  move into a helper both skills call, in the same change.

## Owner labels (slice 3)

Labels come from the channels: the box transcribes each channel on its own,
places the lines on that channel's speech spans, and labels by channel. The
model needs one line per utterance and no timestamps. The cost is double the
audio input, less whenever the detector skips a silent channel.

Measured on 2026-10-27 with invented scripts rendered in synthetic voices:

- **A stereo file with a "left is the owner" prompt does not work.** The
  model labels whoever speaks first `[You]` and alternates. Swapping the
  channels gave the same labels: 12 of 12 on one script, 0 of 12 on the
  other.
- **The model's own line times are unusable.** It times lines as if silence
  were cut out, with a median error of 7 to 10 s.
- **Spans measured from the audio are accurate.** A -40 dBFS energy gate with
  gaps under 0.3 s merged put every turn within 0.1 s of its start.
- **Placing lines on spans in order works.** Match by how long each line
  takes to say (about 2.6 words a second), with a cost for a line stretching
  over a gap longer than 0.8 s. In 10 of 10 runs every label was right and
  every start was within 0.11 s, a backchannel during the other side's line
  included.

Those voices had no room noise, echo or crosstalk. On real calls the spans
come from the detector the box already runs, and the slice ends with a test
on real calls. This labels the owner in calls only;
[speaker-attribution-plan.md](speaker-attribution-plan.md) stays parked for
ambient audio.

## Overlap with the phone (slice 4)

During a call the phone also records the owner's side. A phone chunk mostly
covered by a call recording gets `metadata.covered_by = <call_id>`, and
`sessionize/audio.rs` and the day article read the call rows for that span.
Whether covered chunks are still transcribed, as a fallback if the Mac upload
fails, is decided in this slice. Nothing is deleted.

## Echo on speakers

On the Mac's speakers the mic also picks up the far side. The first version
records `output_route` and does nothing else. Add echo cancellation only if
labels on speaker calls measure wrong. VoiceProcessingIO is the built-in
option, with the start-then-silent failure screenpipe documents.

## Slices

1. **Capture to local files.** Built (a94511455): `CallPolicy` with tests,
   `CallAudioMonitor`, `CallAudioPermission`, the two grants in the health
   payload, and `virtues-collector call-audio`, which runs only this monitor.
   Tested with Meet in Dia only. Still to test: Zoom, Meet in Chrome,
   FaceTime, a Continuity phone call, speakers, and AirPods connecting
   mid-call.
2. **To the box**, as above.
3. **Owner labels**, as above.
4. **Overlap.** `covered_by`, sessionize and the day article.
5. **Settings and manual.** The off switch, the permission row, and a manual
   page about call recording.
