# Mac app sessions and presence

Built 2026-07-13. The code is `skills/mac-ingest/src/sessionize.rs` (server) and
`apps/mac-source/Sources/Core/PresenceMonitor.swift` with `Monitor.swift`
(collector).

## Causes

App time was wrong in both directions: long focused sessions produced no
row, and the most-used "application" was the lock screen.

1. **Sessions were built inside one upload batch.** The collector emits an
   event only on a change, so a long session put its focus in one batch and
   its unfocus in a much later one, and each half was dropped as noise. A
   backlog batch delivered hours of events at once, and merging them
   produced sessions longer than an upload interval. State changes span
   batch boundaries, so a transform that sees one batch cannot group them.
2. **The collector never recorded absence.** Walking away with an editor
   focused looked the same as concentration.

## The `closed_by` design

A focus opens a row in `data_activity_app_session` with `is_open = true`.
The event that ends the session closes the row and writes why. A session
open at the end of a batch stays open, and a later batch closes it.

| Column | Values |
|---|---|
| `closed_by` | `switch` (also a quit), `idle`, `lock`, `suspend`, `stale` |
| `attention` | `active`, `watching` |

- **Absence comes only from OS signals:** lock, the screensaver, fast user
  switching, machine sleep, and input idle polled every 30 seconds. Idle
  onset is back-dated from the system's seconds since last input, so the
  poll interval never counts as work. Focusing `loginwindow`, the
  screensaver or `SecurityAgent` closes the open session as `lock`.
- **Heartbeat.** A collector that dies mid-session never sends the unfocus.
  A heartbeat every 60 seconds advances the open session's end, so the loss
  is at most one interval. A session open longer than 8 hours is closed at
  its last heartbeat as `stale`.
- **Watching.** A video produces no input. `watching` requires the focused
  app to keep the display awake and sound to be playing. The display
  assertion alone was also true of an editor that was indexing.
- **Device scope.** Every open-row query is scoped by `device_id`, or two
  Macs would close each other's sessions.
- **Idle is 10 minutes.** Reading produces no keystrokes, and under-counting
  idle costs less than deleting real attention. Sessions can be derived
  again from the raw events in the lake.

## Decisions

- **`suspend` means the machine slept.** The planned value was `asleep`. A
  Mac can observe its lid closing and cannot observe the owner, and "asleep"
  over a lunch break would tell the day summary that the owner napped.
- **No presence table.** The reason a session ended is on the session, so
  the gap after it explains itself.
- **A gap is never filled with an implicit `active`**, because a gap is also
  what a stopped collector looks like. `stale` separates "the collector was
  not running" from "the owner walked away".
