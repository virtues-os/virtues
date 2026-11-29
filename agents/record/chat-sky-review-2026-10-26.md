# Chat sky review, 2026-10-26

A review of the chat sky as built on `wave` on 2026-10-26: the Day pass,
height as novelty, the four zoom levels ported from the final-round boards,
petals, "Keep this moment", and moving between levels by moving the same
marks. Most of it is uncommitted.

How it was reviewed:

- Against the five personas, primaries first.
- Measured in the browser at 1024×768 in the Oxford (light) theme, in Asgard
  (dark), and at 375×812, on the invented day in the dev database.
- The novelty formula replayed on two invented weeks of visits, because the
  running core server predated the novelty field.
- A separate read of `ChatSky.svelte`, `sky.ts` and `api/sky.rs` for bugs.

## What the chat sky is

An empty new chat shows the owner's day as dots above the composer. A dot
is a moment: a stay, a calendar item, a workout, or last night. Size is how
long it lasted, height is how unusual its place is for that hour and weekday,
and planned items are faint rings after a dotted now mark. Four levels,
changed by scrolling, pinching, minus and plus, or the column of zoom dots:

- **Moment:** one moment opened into a capsule, with what happened inside it
  (arriving, messages, voice notes, purchases) on a line and labeled.
- **Day:** the day so far, with the rest of it folded after now.
- **Context:** the same dots, with the projects, pages and chats they belong
  to labeled above and joined by curves.
- **Week:** each thread as a line across seven days.

Hover names a dot. Click opens up to four petals (place, people, a purchase)
and "Keep this moment". Dragging a dot, or picking it from the `@` menu,
mentions it in the message. Nothing in the sky calls a model.

## How it serves each persona

**Narrative seeker (primary).** Wants their life written with care, in words.

- Serves them: Week storylines, Context threads and "Keep this moment" are
  the most narrative parts. A kept moment is a choice about what mattered.
- Misses them: every word in the sky is written by code ("Studio North",
  "Lunch with David Okafor, Café Rosa"). Nothing says why a moment mattered.
  For a past day the nightly events already carry a summary sentence
  (`wiki_events.event_summary`), and the Moment level could show it under the
  title. The board's hover line for a person you named ("Someone you named")
  is not built.

**Quantified self (primary).** Wants numbers from their own data.

- Serves them: durations (dot size, times on hover), a run's distance, the
  largest purchase, the week's per-thread moment count.
- Misses them: sleep shows only its length. The board shows stages and
  wakings on hover ("deep 1 h 25 m · woke once") and as petals; the sleep
  rows already carry `sleep_stages`. Workouts show no heart rate. Novelty is
  height without a number anywhere, which is fine for a glance but gives this
  persona nothing to read. Week threads show a count of moments, not hours.

**Tech prosumer (secondary).** Wants polish worth showing off.

- Serves them: the glide between levels, the moment opening out of its own
  dot, petals, the arrival once a day.
- Misses them: the visible faults below (the week running under the tab bar,
  the zoom dots colliding with dots and labels, weak contrast in dark themes)
  are exactly what this persona notices first. The share card (D1) is not
  built.

**Recovery (tertiary).** Wants progress and setbacks understood, no streaks.

- Serves them: no score, no streak, nothing gamified.
- Risks harming them: private places (board E2) are not built. A visit to a
  clinic or a meeting is labeled on hover like any other place, and because
  it is rare it rises to the top in the accent color, which spotlights it.
  This should exist before the sky ships to anyone.

**Data sovereign (tertiary).** Wants to see when work leaves their server.

- Serves them: the sky is drawn from the box's own data with no model call.
- Misses them: nothing says so. Mentioning a moment does send it with the
  message to the model provider, which the sky does not mention.

## Measured details

### Size and spacing

| What | Measured | Note |
|---|---|---|
| Sky width | 640px (`min(640px, 100% - 32px)`) | The composer is 608px, so the sky overhangs it by 16px on each side |
| Sky height | Day 140, Moment 210, Context 270, Week 300 | From the boards |
| Sky to composer | 17px | On a phone the composer docks at the bottom and the sky sits about 350px above it |
| Sky top at Week, 768px window | 15px above the chat pane | Runs under the tab bar |
| Dot diameter | 5px (15 min) to 10px (3 h) | `dotSize` |
| Dot touch area | 26px square | Below the 44pt touch guideline; on a phone neighbors are 8px apart, so areas overlap |
| Zoom dot | 20×18px button, 5px dot, 7px current | From the board; small for a finger |
| Night band | 9px per hour asleep, 30–96px | 69px for 7 h 40 m |
| Future strip after now | about 120px at 2:45 PM | Folded by `FUTURE_WEIGHT = 0.25` |

### Type and color

| What | Size | Color | Contrast |
|---|---|---|---|
| Tip title | 13px | foreground | 15.8:1 light |
| Tip second line, week letters, piece labels | 11–12px | `--color-foreground-subtle` | 5.5:1 Oxford; about 3.5:1 Asgard |
| Thread labels, petals | 12–13px | foreground | fine |
| Accent | dots | `--color-primary`: navy in Oxford, light teal in Asgard | 9.5:1 Oxford, 9.2:1 Asgard |
| Ordinary ink | dots | text color at 38–56% | soft on light; dim on dark |
| Planned rings | 1px | text color at 24% | nearly invisible in Asgard |

### Motion

| What | Duration and easing | Board |
|---|---|---|
| Moving between levels (place, size, sky height, labels, now mark, glints) | 650ms `cubic-bezier(.22,1,.36,1)` | same |
| A new mark appearing (pieces out of the capsule, week dots) | 420ms ease-out, from scale 0.4 | similar |
| Curves and thread labels fading in | 450–500ms, 50ms apart | 500ms, 60ms apart |
| Arrival, once a day | 700ms each, 70ms apart, at most 1.3s | same |
| Breathing, every dot, always | 6–13s, opacity 1 → 0.6 | same |
| Ongoing pulse | 2.8s, ring scales to 2.2 and fades | the board has a still ring |
| Petals | 260ms spring with overshoot, 45ms apart | 420ms, no overshoot |
| Glint | 3.2s | 5s |
| Tip | 160ms fade | 160ms fade with a 3px rise |
| Reduced motion | all of the above off | same |

About a dozen animations run at all times (breathing plus the pulse). They
animate opacity and transform only, so the compositor handles them.

### Encodings

The Day level now carries nine things: size (duration), height (novelty),
accent (unusual or now), ring (planned), pulse (now), glint (kept), mention
ring, the night band, and the now mark. On 2026-10-22 "too many encodings"
was one of the reasons round 2 was rejected. Two of them say the same
thing: a moment at novelty 0.7 or more is both high and in the accent. The
board uses darker ink for unusual and keeps its blue for interaction (lit,
open, links, kept).

## Problems, most serious first

1. **Private places are not built.** See the recovery persona above. The
   board's version: no label anywhere, "Only you can see what this was" on
   hover, one petal, "Talk about this privately".
2. **The tall levels run off the top on short windows.** At 1024×768 the
   Week level's top is 15px above the chat pane. The height should be capped
   to the room above the composer, or the levels scaled to fit.
3. **The accent says novelty twice.** Height already says it. Keep the accent
   for now, lit, open and kept, and let darker neutral ink carry "matters"
   once there is a signal for it.
4. **The zoom dots overlap the sky.** Lined up with the composer's right edge,
   they sit inside the sky's right edge, where the future rings, the week's
   "Sun" and a moment's end label are drawn. The sky should end where the
   composer ends, so the column sits just outside it.
5. **Dark themes lose the quiet parts.** Subtle text is about 3.5:1 in
   Asgard and planned rings at 24% almost disappear. Both need a dark-theme
   floor.
6. **Phones.** The sky floats far above the docked composer, touch areas
   overlap, and the zoom dots are too small to hit. A phone needs its own
   placement (the sky just above the composer) and larger targets.
7. **The keyboard cannot reach a dot.** Dots are `aria-hidden`; the `@` menu
   can mention any moment, but keeping one, or opening its petals, needs a
   pointer.
8. **Routine does not sit low enough.** The replay put a desk visited every
   weekday morning for two weeks at 0.29, not near 0, because the hour
   kernel (`HOUR_KAPPA = 2`) is wide enough that the morning's home visits
   dilute it. A sharper kernel for the place share, or no square root, would
   spread routine and unusual further apart. Planned items have no place, so
   they always sit halfway up.
9. **First days scatter at random.** With fewer than three days of visits the
   sky falls back to the old scatter. The board's first-days version keeps
   the ink plain and notes "Your server started on Tuesday night" in the week.
10. **Small departures from the board:** the petals spring with overshoot
    where the board eases, the glint runs faster, the tip has no rise, and the
    pulse moves where the board's ring is still.

## Problems in the code

From the separate read of the code, most serious first. Line numbers are as
of this review.

1. **"Keep" at the Moment level blanks the sky.** `toggleKeep` clears the
   moment cache (`details = {}`), and the Moment level then has nothing to
   draw until you zoom out and back. The capsule's moment is a separate
   object from the day's, so the Day level does not show the glint either,
   and the module's 60-second cache of today still holds the old state. Fix:
   set `kept` on every cached copy of that moment instead of clearing, and
   drop the module cache.
2. **The week can tie up the database pool.** The core pool defaults to 5
   connections with a 10-second wait (`database/mod.rs`). `get_week` assembles
   7 days at once, each reading 60 days of visits, then runs the context
   matcher for each day, with two leading-`%` `LIKE` scans per person or
   place, repeated for every day the same place appears. Chat and ingest
   requests wait behind it. The client also caches the week by the day it
   was opened from, not by its Monday, so two days of one week fetch it
   twice. Fix: at most two days at a time, one read of the visits for the
   whole span, each subject matched once per week, and a cache keyed by
   Monday.
3. **The keyboard cannot reach a dot** (problem 7 above, in more detail).
   Petals, Keep, other days of the week and a moment's pieces are pointer
   only, and a change of level is not announced.
4. **Times are an hour off on a daylight-saving day.** The server sends hours
   elapsed since midnight and the client shows them as clock time, so on the
   spring-forward day a 3:00 PM meeting reads 2:00 PM. Phoenix has no daylight
   saving, which is why the dev data never showed it. Fix: send wall-clock
   hours, and convert back to instants the same way on the server.
5. **The day is read once.** A new chat left open from 9 AM still draws now
   at 9 AM in the afternoon, and after midnight it keeps yesterday as today.
   Fix: read the day again when the window regains focus, and every few
   minutes at the Day level.
6. **A pinch can leave a finger counted.** If a pinch changes level, the dot
   holding the pointer capture is removed, and a finger lifted outside the
   sky is never forgotten. After that every single touch counts as two. Fix:
   listen for `pointerup` and `pointercancel` on `window` as well.
7. **One trackpad flick can move two levels.** The wheel rests a fixed 450ms
   after a step while macOS inertia keeps scrolling for about a second. Fix:
   extend the rest while events keep arriving.
8. **Moving between levels costs a layout every frame.** It animates `left`,
   `top`, `width` and `height` on 30–60 elements for 650ms; `transform` would
   not. Hidden dots keep breathing; they should not.
9. **A failed level load is silent.** `goTo` swallows the error, so a broken
   route looks like a dead zoom dot.
10. **The `LIKE` patterns are loose.** Ids are not escaped (`_` in `pl_rosa`
    matches any character), the chat lookback has no upper bound for a past
    day, and `LIMIT 5` has no order.
11. **Week labels run off the left edge on a phone.** The gutter is 75px at
    phone width and a label can be 220px.
12. **Smaller:** the arrival is marked as played even when the mark shows
    instead; a fast double click on Keep sends both requests at once; two
    quick zoom-ins into a moment can both pass the `moving` guard.

Checked and fine: no reactive work on pointer moves, every listener and the
`ResizeObserver` removed on teardown, no key collisions between levels, the
week's Monday and grouping, the night's negative hours, the spend filter, no
swallowed query errors, and the migration.

## What works

- Moving between levels by moving the same dots. Day to Context leaves the
  day still on screen and draws the threads in above it; a moment opens out
  of its own dot and the rest of the day slides off the edges.
- The Moment level's labeled pieces, after the three-row placement.
- Drag, the `@` menu's Today group, and mention rings across all levels.
- The server's assemblers are pure where they can be and tested on invented
  fixtures, including database tests for links, context, week and keeping.

## Suggested order

1. The bugs that show: Keep at the Moment level, the week's load on the pool,
   daylight-saving hours, and reading the day again (code problems 1, 2, 4
   and 5).
2. Private places (problem 1).
3. Fit the tall levels to the window, and end the sky at the composer's edge
   (problems 2 and 4).
4. One meaning for the accent, and dark-theme floors (problems 3 and 5).
5. Sleep stages and wakings on hover and as petals, and the event summary
   under a past moment's title (the two primaries).
6. Phone placement and touch targets, keyboard access to dots, and the pinch
   and wheel fixes (problems 6 and 7; code problems 3, 6 and 7).
7. Animate with `transform`, and tune the routine kernel on real data,
   read-only on dragon (code problem 8; problem 8).

## Fixed the same day

- **Keep at the Moment level:** `kept` is set on every copy of the moment the
  chat has read, and today's shared read is forgotten. A second click waits
  for the first.
- **The week's load:** past visits are read once for the week, at most two
  days are assembled at a time, and the context matcher runs once across the
  seven days, looking each person or place up once. The client keeps a week
  by its Monday. The chat lookup is bounded at the end of the span, ordered,
  and matches ids literally.
- **Daylight-saving hours:** the server sends wall-clock hours from the day's
  local midnight (`DayClock`), and turns hours back into instants the same
  way.
- **Reading the day again:** when the window regains focus or the tab becomes
  visible, and every five minutes, at most once a minute; past midnight,
  today moves on.
- **Scrolling between levels:** one wheel gesture (events less than 160ms
  apart) moves at most one level, so a trackpad's momentum cannot move two.
  The sky leans toward the next level as a gesture builds, and the target
  zoom dot grows with it. Both spring back when a gesture stops short, and
  the first and last levels give a little. The levels either side are read
  when a gesture starts.

"Keep this moment" was removed later the same day: it saved a moment and drew
a glint, and nothing else read what it saved. Migration 0063, which made its
table, was deleted before anything but the dev database ran it. A note on a
moment is the idea to try in its place.
