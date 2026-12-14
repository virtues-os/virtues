# Place questions plan

**Status:** first built 2026-11-28 (`wave` 9679dcb41). The rule was
narrowed on 2026-12-14 after the owner found the questions cluttered the
Inbox: three tests that ask less, one question at a time, and a purchase
names a place without a question. The card itself (clues from the day, an
answer in your own words, the map) is being redesigned with the owner. The
plan records no check on a server with map files.

Which places your server asks you to name, how many it shows at once, and the
map-first page that asks. Before this plan it asked about every place it could
not name, with no limit.

## Decided

The owner's words, 2026-11-28:

- On the map-first boards: "I like the idea of Callout on the pin. and that
  way once that location res is done, it can go to the next one."
- "i also like how simple the map on top notes below is"
- He asked for "a good determinisitc formula" and whether to "cap X like 10
  location resolutions per day or week or something so user isnt overwhelmed",
  and noted that "sometimes though, the noon repeating ones are the most
  'salient and significant'".

The owner's words, 2026-12-14, on the first rule's questions:

- Asking should be only for places that matter to the story of a whole
  life, not every museum on a trip: "only the important things really or
  novel or salient or 'favorites' as such".
- "we need less asking about location resoultion, it's annoyingly
  cluttering up my inbox."
- The owner approved the narrower rule below ("Yes, go") over 2026-12-14's
  proposal: Home and Work, places you keep going back to, where you slept on
  a trip, and places with a favorite photo; one question at a time; a
  purchase names a place.

## The rule

It is in `virtues-core/src/api/place_review.rs` (`review()`), with each
number as a named constant.

**Named without a question:** a place the map has within 60 m that you paid
at during a stay. The card purchase must carry a time of day, and its
merchant must match the map's name: the same words, or one name's words
begin the other's with two words or more. A purchase made online during a
stay matches nothing the map has there. Two places paid at in one place's
stays name nothing. A clear map match is also taken without asking.

**Never asked:** a place with a title, a place marked "just passing through"
or set aside with Not now, and a place whose only visit is one stop under 30
minutes. A long visit, an ordinary photo and a calendar event ask nothing by
themselves: such a place keeps its city as its title.

**Asked when one of three tests passes,** each over the last 8 weeks:

| Test | Passes when |
|---|---|
| You keep going back | stays on 3 or more separate local days |
| You slept there on a trip | a stay through the small hours at a place that is not home, one place a trip |
| A favorite photo | a photo you marked as a favorite, taken within 150 m during a stay |

A trip is nights at places 50 km or more from home whose stays lie at most 2
days apart. Its main place is the one with the most time there, whichever
test it passed, and the trip's other places are not asked about for their
nights. A night near home, at a friend's, is no trip and is asked about.

Each question shows its test as one reason line ("You've been here on 6 days
since Oct 3."). The 8-week window keeps a long import from becoming a pile of
questions; an old place is asked about again only if you go back to it.
Rejected: a weighted score, which needs tuning and cannot explain itself.

**Order:** Home, then Work; then "You keep going back", most hours first;
then the other two tests, most recent first. Ties break on the place id.

**How many:** one at a time, and at most one new one a local day
(`shown_at` on the place is what the daily limit counts). Nothing shows how
many are waiting. "Name more places" (`?more=1`) continues past the limit
and then offers places that passed no test, one at a time. Not now sets a
place aside for a week, and twice stops the asking; you can still name it
from its page. Rejected: a weekly cap, which would stop the sitting where you
want to do ten.

## The page

`QuestionDetail.svelte` and `PlaceMap.svelte`. The map shows where your phone
was during the place's stays (up to 300 points) and the named places nearby
as pins. The question is a callout on the place's pin, and picking another
pin moves it there, which answers a building with two places in it.
Answering moves to the next place.

## Where the build differs from the plan

- **A calendar event is no test and names nothing.** A question whose
  stays overlap a calendar event at a nearby place asks about that place
  first (`suggested`).
- **A purchase's name is worked out when a place is read**, like the map's
  match, and never stored.
- **No arrival route and no building outline.** No cheap source for the
  route was found.
- **The `confirmed` list is gone** from `GET /api/timeline/places/review`.
  Filling it meant looking up every place on every read.
- **The basemap is blank on a dev server with no map files.** The points,
  pins and callout draw regardless.

## Open questions

1. The numbers: 3 days, 30 minutes, 150 m, 50 km, 2 days between a trip's
   nights, 8 weeks, one at a time, one new a day, and two Not nows. All are
   picks.
2. Whether the card shows clues from the stay (what you talked about, what
   you paid for, photos) and takes an answer in your own words. Being
   designed with the owner.
3. Whether a favorite photo should also count when it has no location, by
   its time alone. Pick: no; the photo must be within 150 m.

## Who it serves

Narrative seeker: only the places a life's story hangs on are asked about:
where you keep going, where you slept on a trip, and where you took a photo
you kept. Quantified self: the places with the most hours are named first,
and a place you paid at is named at once, so the hours in your days and
charts are right sooner. Recovery: one question at a time, no pile and no
count of what is left. Data sovereign: each question says which test it
passed. Tech prosumer: one map, one callout, one tap.

## Related

The standing queue once planned for what your server does not know is
archived ([narrative-resolution-plan.md](../archive/narrative-resolution-plan.md)).
[inbox-list-plan.md](inbox-list-plan.md) and
[inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md) cover the Inbox,
where these questions are listed.
