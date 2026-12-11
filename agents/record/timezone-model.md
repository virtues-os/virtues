# Timezone model — two timezones: box `home` + per-day user location (RFC)

Implemented 2026-06-25. The code is `virtues-core/src/timezone.rs`.

## The failure this fixed

Nothing populated the profile's timezone, so the day page fell back to a
36-hour window that started at UTC midnight. For an owner west of UTC that
window reached into the previous evening, and Today showed yesterday's
records beside today's. A missing zone now falls back to the 24-hour UTC day
(`day_bounds` in `api/day_summary.rs`).

## The model

Every timestamp is stored in UTC. A zone is applied only at the edges: day
boundaries, cron and display.

1. **`app_user_profile.home_timezone`** is the zone of the server's physical
   location, read from the server's own clock (`system_timezone`). It is
   stable, it anchors cron, and it is the last fallback for a day's zone.
2. **`wiki_days.start_timezone`** is the zone the owner woke up in that day.
   The day page renders in it.

`day_timezone` resolves a day's zone in this order:

1. The locked `start_timezone`, once the day summary has written it. A
   locked past day is never resolved again, because that could move its
   window by hours.
2. The zone of the day's first located point (`first_point_timezone`,
   resolved offline with `tzf-rs`).
3. `home_timezone`, and UTC only when the profile cannot be read.

The day-sources request (`resolve_render_timezone` in `api/wiki_streams.rs`)
adds one step before the last. For an in-progress today with no located
points it uses the viewing device's zone, which the web client sends as
`?tz=`. That step never applies to a past day. "Today" is computed in
`home_timezone`.

`day_window` turns `day_timezone` into the day's UTC bounds. Narration, audio
and message sessions, the location timeline, the calendar, the sky and the
sleep step all window a day through these two functions. Sleep belongs to
the day the owner wakes on, in that day's zone.

## Decisions

All were made on 2026-06-25.

1. **Two timezones.** The server's home zone and the per-day zone answer
   different questions, and the bug came from having neither.
2. **A day's zone is fixed when the day starts.** A move during the day
   shows up as the next day's zone.
3. **The source is the first located point of the day.** The most common
   zone of the day would change as the day went on. The same value is used
   live and at the end-of-day lock, so the two agree on a travel day.
4. **The viewing device's zone is a fallback only**, for a today with no
   located points. It never moves a day that has a GPS track.
5. **`home_timezone` is a pure read** (`get_timezone`).
   `ensure_home_timezone` seeds it once at startup, before the scheduler
   resolves cron zones.
6. **One zone per day.** `wiki_days.end_timezone` was dropped. A day that
   crosses zones keeps the zone it began in.
7. **No backfill** of past days.

## A server in a datacenter

A datacenter server reads `UTC` from its clock, which is wrong for the
owner. Pairing corrects it: when `home_timezone` is unset or `UTC`,
`pair.rs` takes the pairing device's reported zone. A server set up at home
keeps its own zone, so a travelling phone cannot move it.

## Known limitation

On a travel day with a GPS track, the server windows today in the first
point's zone, but `start_timezone` is not written until the end-of-day lock.
Until then the web page has no per-day zone and renders times in the
browser's zone. The set of records shown is right, and the displayed times
are off by the travel offset for the rest of that day. Closing the gap
means returning the resolved zone on the today fetch.

## Not built

Zone changes within a day (a `data_timezone` segment timeline). One zone per
day has been enough.
