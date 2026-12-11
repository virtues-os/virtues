# Chat sky review, 2026-10-26

A review of the chat sky as built on `wave` on 2026-10-26. The sky has been
paused since. On 2026-12-01 `ChatSky.svelte`, `sky.ts` and `api/sky.rs` are
in the tree and the `/api/sky/*` routes are served, but nothing mounts the
component. The Inbox views and the home tiles use helpers from `sky.ts`.
Read the open problems below before turning the sky back on.

It was reviewed against the five personas, measured in the browser at
1024×768 in a light theme (Oxford) and a dark one (Asgard) and at 375×812 on
invented data, and read separately for bugs. The novelty formula was
replayed on two invented weeks of visits.

## What the chat sky is

An empty new chat shows the owner's day as dots above the composer. A dot is
a moment: a stay, a calendar item, a workout, or last night. Size is how
long it lasted, height is how unusual its place is for that hour and
weekday, and planned items are faint rings. There are four levels: one
moment opened into its pieces, the day, the day with the projects, pages
and chats its moments belong to, and the week as one line per thread. Hover
names a dot, click opens petals, and dragging a dot mentions it in the
message. Nothing in the sky calls a model.

## What each persona gets

- **Narrative seeker (primary).** The week's storylines and the context
  threads are the narrative parts. Every word is written by code, and
  nothing says why a moment mattered. A past moment could show its
  `wiki_events.event_summary` sentence under the title.
- **Quantified self (primary).** Durations, a run's distance, the largest
  purchase. Sleep shows only its length although the rows carry
  `sleep_stages`, workouts show no heart rate, and novelty has no number
  anywhere.
- **Tech prosumer.** The glide between levels and a moment opening out of
  its own dot. The visible faults below are what they see first.
- **Recovery.** No score and nothing gamified. Private places are not
  built, the first open problem.
- **Data sovereign.** The sky is drawn from the server's own data with no
  model call. The review asked the sky to say so. The persona rules now
  forbid marks about where work runs, so that is dropped.

## Measurements

| What | Measured |
|---|---|
| Sky width against the composer | 640px against 608px, so it overhangs by 16px a side |
| Top of the Week level in a 768px window | 15px above the chat pane, under the tab bar |
| Dot touch area | 26px square. On a phone neighbors are 8px apart, so areas overlap |
| Zoom dot | 20×18px button with a 5px dot |
| Subtle text (tip second line, week letters, piece labels) | 5.5:1 in Oxford, about 3.5:1 in Asgard |
| Planned rings, 1px at 24% of the text color | nearly invisible in Asgard |
| Routine desk in the replay | 0.29, where routine should sit near 0 |

The Day level carried nine encodings: size, height, accent, ring, pulse,
glint, mention ring, the night band and the now mark. "Too many encodings"
was one reason round 2 was rejected on 2026-10-22.

## Open design problems, most serious first

1. **Private places are not built.** A visit to a clinic or a meeting is
   labeled on hover like any other place. Because it is rare it rises to the
   top in the accent color, which spotlights it. Build this before the sky
   ships to anyone. The board's version has no label and one petal.
2. **The tall levels run off the top of short windows.** Cap the height to
   the room above the composer, or scale the levels to fit.
3. **The accent says novelty twice.** A moment at novelty 0.7 or more is
   both high and in the accent. Keep the accent for now, lit and open.
4. **The zoom dots overlap the sky.** They sit inside its right edge, over
   the future rings and the week's last day. End the sky at the composer's
   edge so the column sits outside it.
5. **Dark themes lose the quiet parts.** Subtle text and planned rings need
   a dark-theme floor.
6. **Phones.** The sky floats far above the docked composer, touch areas
   overlap, and the zoom dots are too small to hit.
7. **The keyboard cannot reach a dot.** Dots are `aria-hidden`, opening
   petals needs a pointer, and a change of level is not announced.
8. **Routine does not sit low enough.** The score is one minus the square
   root of the place's weighted share (`score_routine`), and the hour kernel
   is wide enough that other morning visits dilute a daily desk. A sharper
   kernel, or no square root, would spread routine and unusual apart.
   Planned items have no place, so they always sit halfway up.
9. **First days scatter at random.** With fewer than three days of visits
   nothing is scored and the dots scatter.
10. **Small departures from the board.** The petals overshoot where the
    board eases, and the pulse moves where the board's ring is still.

## Open problems in the code

- **A pinch can leave a finger counted.** If a pinch changes level, the dot
  that captured the pointer is removed, and a finger lifted outside the sky
  is never forgotten. Listen for `pointerup` and `pointercancel` on
  `window`.
- **Moving between levels costs a layout every frame.** It transitions
  `left`, `top`, `width` and `height` on 30 to 60 elements for 650ms.
  `transform` would not.
- **A failed level load shows nothing.** `goTo` logs the error to the
  console and the zoom dot looks dead.
- **Week labels can run off the left edge on a phone.** A label can be 220px
  wide and the gutter was 75px.

## Fixed the same day

- **The week tied up the database pool.** Past visits are now read once for
  the week, at most two days are assembled at a time, and each person or
  place is matched once.
- **Times were an hour off on a daylight-saving day.** The server sent hours
  elapsed since midnight and the client showed them as clock time. The dev
  data's time zone has no daylight saving, so it never showed. The server
  now sends wall-clock hours (`DayClock`).
- **The day was read once.** It is read again when the window regains focus
  or the tab becomes visible, and on a timer.
- **One trackpad flick moved two levels.** Wheel events less than 160ms
  apart are one gesture, and one gesture moves at most one level.

"Keep this moment" was removed later the same day: nothing read what it
saved. A note on a moment is the idea to try in its place.
