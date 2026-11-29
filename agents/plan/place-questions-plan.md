# Place questions plan

Which places your server asks you to name, how many it shows at once, and the
map-first page that asks. Today it asks about every place it cannot name, with
no limit, so a server with a year of history, or an import of several years,
can have hundreds of place questions waiting in the Inbox. This plan replaces
"ask about everything" with three tests anyone can read, a small number shown
at a time, and a page where answering one moves you to the next.

Who it serves, primaries first:

- **Quantified self:** the places that hold your hours get named first, so the
  hours in your days and charts are right sooner.
- **Narrative seeker:** a single visit that mattered (a night away, a long
  afternoon somewhere new) is asked about, so your days can name it.
- **Recovery:** no pile of questions and no count of what is left. The list
  never grows into something you are behind on.
- **Data sovereign:** each question says which test it passed, so you can see
  what your server is going on.
- **Tech prosumer:** one map, one callout, one tap, and the next place.

## What the code does today

`api/place_review.rs`, `review()`:

- Every `wiki_places` row with at least one `data_location_visit` becomes a
  question unless it has a title already: a name you gave, Home or Work, or a
  clear match on the map (`maps::naming`). A single short stop counts.
- Home and Work are asked first ("Is this home?", "Is this where you work?"),
  then every other place by total time, most first.
- "Just passing through" (`metadata.passing_through`) removes a place. "Not
  now" sets `metadata.ask_after` a week out (`LATER_DAYS`).
- `tiles.name()` runs for every place on every read, including places that end
  up confirmed. With many places that is many tile lookups per Inbox load.
- There is no cap, and nothing records when a question was first shown.

On the web, `stores/questions.svelte.ts` loads the whole list and
`inbox/items.ts` puts every question in Triage, which shows eight rows and
"Show all" (`SECTION_SHOWN`). `components/inbox/QuestionDetail.svelte` draws
one question: the coordinates on a `MovementMap`, four weeks of hours as a
strip of day columns, and the answers.

A question's payload already carries what a map needs for nearby places:
`naming.candidates` (named places within 60 m) and `naming.lodging`.

## Decided

The owner's words, 2026-11-28:

- On the map-first boards: "I like the idea of Callout on the pin. and that
  way once that location res is done, it can go to the next one."
- "i also like how simple the map on top notes below is"
- He asked for "a good determinisitc formula" and whether to "cap X like 10
  location resolutions per day or week or something so user isnt overwhelmed",
  and noted that "sometimes though, the noon repeating ones are the most
  'salient and significant'". The rule below is the answer to that; its
  numbers are proposals until he confirms them.

## The rule (proposed)

Every number here is a pick, listed again under Open questions.

### Never asked

- A place with a title already (as today).
- A place marked "just passing through", or set aside with Not now (as today).
- A place whose only visit is one stop under 30 minutes.

### Asked when any one of three tests passes

Each test reads the last 8 weeks only.

| Test | Passes when | The question's reason line |
|---|---|---|
| You keep going back | stays on 3 or more separate local days | "You've been here on 6 days since Oct 3." |
| You stayed a long time | one stay of 3 hours or more, or a stay through the small hours at a place that is not home | "You spent the night here on Nov 14." |
| Something else marks it | a `data_content_photo` taken within 150 m during a stay, or a `data_calendar_event` during a stay whose location starts with the name of a place the map has within 60 m | "You took photos here on Nov 9." |

Tests over a weighted score: a score needs tuning and cannot explain itself,
while each test is one sentence the question can show. The 8-week window is
what keeps a long import from turning into hundreds of questions. An old place
becomes a question again only if you go back to it.

A short stop that overlaps a calendar event whose `location_name` matches a
named place within 150 m takes that name without a question.

### Order

1. Home, then Work (as today).
2. "You keep going back", most hours in the window first.
3. "You stayed a long time", then "Something else marks it", most recent
   first, while you still remember the visit.

Ties break on the place id, so the same data always gives the same order.

### How many

- **Three place questions in Triage at a time.** The rest wait. Nothing shows
  how many are waiting.
- **At most five new questions a day.** A question is new the first time it is
  shown. A trip that adds a dozen places fills in over a few days.
- **"Name more places"** at the end of the flow keeps going past the daily
  five, and also offers places that passed no test, one at a time, for anyone
  who wants to tidy their record.
- **Not now twice** stops asking about a place. You can still name it from its
  day or its place page.

No weekly cap: it would hold back the sitting where you want to do ten.

## The page (proposed)

From the map-first boards in the "Place question" Claude Design canvas: the
"Map on top, notes below" layout with the "Callout on the pin" answer.

- The map fills the top of the right side and draws:
  - where your phone was during the place's stays, as points, darker where they
    gather;
  - the outline of the building they fall in;
  - the route you usually arrive by;
  - the named places nearby as pins (`naming.candidates`).
- The question is a callout on the place's pin: the place, "Is this where you
  work?" or "What is this place?", and the answers. Pick another pin and the
  callout moves to it, so a building with two places in it is answered by
  choosing the right pin.
- Under the map, one line of notes: the reason line from the test, and the
  hours.
- Answering moves the map to the next waiting place. When none is left, or
  today's five are done, it says "That's all for now", with "Name more places"
  under it.
- Not now and "just passing through" stay as they are.

The map needs tiles that load: the current page draws blank tiles on the dev
stack, which slice 4 checks first.

## What is built (2026-11-28, on wave, not committed)

Slices 1, 2, 4 and 5 are built and 6 in part, checked against invented places
on a dev server. Where the build differs from the slices below:

- **The calendar match names nothing by itself.** Naming a short stop without
  a question would mean writing during a read, or teaching every reader of a
  place's title about the calendar. Instead a question whose stays overlap a
  calendar event at a nearby place asks about that place first ("Were you at
  …?", with "Your calendar says …"), in `suggested`.
- **No arrival route.** The map draws the phone points, the place and the
  nearby pins; no cheap source for the usual route was found.
- **The `confirmed` list is gone** from `GET /api/timeline/places/review`.
  Nothing read it after the Timeline page was removed, and looking up every
  place to fill it was the cost this plan set out to cut.
- **"Name more places" offers places that passed no test, biggest first, and
  stamps nothing.** It skips places the map names clearly.
- **The basemap is blank on a dev server with no map files.** The page draws
  the points, pins and callout regardless. Not checked on a box with maps.

Not built: slice 3 as written (above), and the trip question (open question
3).

## Slices

1. **The rule on the server.** In `review()`: the never-asked filter, the three
   tests over an 8-week window, the order, and a reason on each question
   (`reason: { test, day }`; the web writes the sentence). Run `tiles.name()`
   only for places that pass a test, and for Home and Work. Tests for each test
   and for the order.
2. **How many.** Record when a question is first shown (`metadata.shown_at` on
   the place), return at most three, and release at most five new ones per
   local day. "Not now" counts its uses (`metadata.later_count`) and stops at
   two. A `?more=1` read returns the next place past the cap for "Name more
   places".
3. **The calendar match.** A short stop with a matching calendar location is
   named without a question. Tests with an invented event.
4. **What the map needs.** Add the stay points to the question (from
   `data_location_point` during the place's stays, thinned to a few hundred)
   and the arrival route if one is cheap to find; otherwise leave the route
   out. Find out why the question's tiles are blank.
5. **The page.** Rebuild `QuestionDetail.svelte` as map on top with the
   callout on the pin, the notes line, and the move to the next place. Triage
   shows the three questions the server returns.
6. **Name more places.** The end-of-flow link and the one-at-a-time walk.

Slices 1 and 2 fix the overload on their own and can ship before the page.

## Open questions

1. The numbers: 3 days, 3 hours, 30 minutes, 150 m, 8 weeks, 3 at a time, 5 a
   day, and two Not nows. All are picks.
2. Whether a night away counts at any distance, or only away from home's city.
   Pick: any place that is not home.
3. Whether places from a trip become one question ("You were in Lisbon Nov 3
   to 7. Name the places?") instead of one each. Pick: one each for now.
4. Whether "Something else marks it" also counts messages sent from there.
   Pick: no; photos and calendar only, since both carry a time and a place.

## Related

- [narrative-resolution-plan.md](narrative-resolution-plan.md): the standing
  queue of what your server does not know. This plan is its "a place visited
  above N times with no label" generator, made concrete for places.
- [inbox-list-plan.md](inbox-list-plan.md): Triage, where these questions are
  listed.
