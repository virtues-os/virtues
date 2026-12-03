# Audio collector

How the phone records ambient audio in the background. The code is
`apps/web/plugins/audio/ios/Sources/Audio.swift`, and its comments carry the
reasoning for each decision. This page keeps the rules a change must not
break. Schedules and muted places are in
[audio-schedule-places.md](audio-schedule-places.md).

## The keepalive rule

**A live recording session is what keeps the app running in the
background.** With the `audio` background mode and an active capture, iOS
lets the app run indefinitely. When capture stops, the app is suspended
within the normal grace period.

Research on 2026-07-10 established two facts:

1. **iOS never starts the microphone from the background.** The error is
   `561145187` (`cannotStartRecording`). It applies under
   `beginBackgroundTask`, while continuous location keeps the process alive,
   and on a relaunch for a location event. iOS checks why the process is
   awake, and a location wake, a processing task or a timer does not grant
   the microphone.
2. **A stop and restart at a chunk boundary is a background start.** One
   `AVAudioRecorder` per chunk therefore dies at the first boundary reached
   in the background.

What follows from them:

- One `AVAudioEngine` is armed in the foreground and never stopped. A tap
  writes 16 kHz mono AAC at about 24 kbps, and every five minutes it swaps
  the output file.
- After a call, a kill or a refused re-arm, capture resumes when the owner
  next opens the app. A notification fires after five minutes of unintended
  silence, and never during a call or a CarPlay pause.
- A background re-arm runs only inside a short window (`recoveryUntil`) that
  opens when iOS hands audio back to a recorder that ran in this process: an
  interruption ends, a device switches, the engine configuration changes,
  media services reset, or the car disconnects. Retries on a timer and on
  location wakes were removed on 2026-10-13. None had ever succeeded, and
  each one reconfigured the audio session the whole phone shares, which a
  tester heard as dropouts in music and car audio about once a minute.
- A mute stops the chunk writing and keeps the engine armed. A microphone
  released at night would stay off until the owner next opened the app.

## Failure classes

- **The file is finalized when it is deallocated.** `AVAudioFile` writes its
  `moov` atom in its destructor. A second strong reference kept past the
  swap ships an undecodable chunk, and the transcriber invents text for it.
- **The tap can stop with no error.** On iOS 18.4 and later an interruption
  can leave the engine running while no buffers arrive. Each buffer is
  stamped, and a five-second watchdog rebuilds the tap when the stamp goes
  stale.
- **`.allowBluetooth` (HFP) takes the AirPods microphone** in mono call
  mode. The session uses `.allowBluetoothA2DP`, which is output only.
- **`.defaultToSpeaker` in the category stalls recording** after a switch
  from speaker to AirPods. Re-activating would seize a route another app
  owns, and iOS refuses that on every retry.
- **A record session on a CarPlay route moves the car's audio to the phone
  speaker.** While a car port is present the engine stops and the session is
  released, in the foreground too. An inactive session can omit CarPlay
  from its route, so the pause ends only on `.oldDeviceUnavailable` naming
  the car, or on a foreground check.
- **Re-arming every five seconds during an alarm cut the alarm short.** A
  notified interruption sets a hold, and re-arms slow to one a minute until
  an event ends it.
- **Deleting a chunk before the outbox accepted it lost recordings when the
  disk was full.** The device deletes a chunk only after the outbox takes
  it. Past about 1 GiB of queued microphone payload the outbox refuses new
  chunks and never evicts accepted ones, because an accepted row is the only
  copy.

## Silence

Every chunk is kept, because ambient sound helps describe a day. Only a
dead chunk (average below −60 dBFS and peak below −50) ships as metadata
with no audio. A muted interval ships a marker with `muted_by`, so the
server can tell a chosen silence from a stopped collector.

## App Store constraints

An always-on ambient microphone is a Guideline 2.5.4 rejection pattern. App
Review needs four things:

- a visible recording state and control inside the app;
- an app that is usable with audio off;
- a usage string that says plainly what is recorded;
- review notes saying the audio goes to the owner's own server.

The orange microphone indicator stays on while recording, and the app has
to explain it to the owner.
