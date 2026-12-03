# Place questions plan

**Status:** built except the trip question (open question 3), with the
calendar match built differently. Committed on `wave` (9679dcb41,
2026-11-28) and in the prereleases from `v0.2.0-staging.15`; no stable
release carries it (tags read 2026-12-01). The numbers are picks the owner
has not confirmed, and the plan records no check on a server with map files.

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
  'salient and significant'". The rule below answers that.

## The rule

It is in `virtues-core/src/api/place_review.rs` (`review()`), with each
number as a named constant.

**Never asked:** a place with a title, a place marked "just passing through"
or set aside with Not now, and a place whose only visit is one stop under 30
minutes.

**Asked when one of three tests passes,** each over the last 8 weeks:

| Test | Passes when |
|---|---|
| You keep going back | stays on 3 or more separate local days |
| You stayed a long time | one stay of 3 hours or more, or a stay through the small hours at a place that is not home |
| Something else marks it | a photo taken within 150 m during a stay, or a calendar event during a stay whose location starts with the name of a place the map has nearby |

Each question shows its test as one reason line ("You've been here on 6 days
since Oct 3."). The 8-week window keeps a long import from becoming a pile of
questions; an old place is asked about again only if you go back to it.
Rejected: a weighted score, which needs tuning and cannot explain itself.

**Order:** Home, then Work; then "You keep going back", most hours first;
then the other two tests, most recent first. Ties break on the place id.

**How many:** three at a time, and at most five new ones a local day
(`shown_at` on the place is what the daily limit counts). Nothing shows how
many are waiting. "Name more places" (`?more=1`) continues past the five and
then offers places that passed no test, one at a time. Not now sets a place
aside for a week, and twice stops the asking; you can still name it from its
page. Rejected: a weekly cap, which would stop the sitting where you want to
do ten.

## The page

`QuestionDetail.svelte` and `PlaceMap.svelte`. The map shows where your phone
was during the place's stays (up to 300 points) and the named places nearby
as pins. The question is a callout on the place's pin, and picking another
pin moves it there, which answers a building with two places in it.
Answering moves to the next place.

## Where the build differs from the plan

- **The calendar match names nothing by itself** (slice 3), because naming
  without a question would mean writing during a read. A question whose
  stays overlap a calendar event at a nearby place asks about that place
  first (`suggested`).
- **No arrival route and no building outline.** No cheap source for the
  route was found.
- **The `confirmed` list is gone** from `GET /api/timeline/places/review`.
  Filling it meant looking up every place on every read.
- **The basemap is blank on a dev server with no map files.** The points,
  pins and callout draw regardless.

## Open questions

1. The numbers: 3 days, 3 hours, 30 minutes, 150 m, 8 weeks, 3 at a time, 5 a
   day, and two Not nows. All are picks.
2. Whether a night away counts at any distance, or only away from home's
   city. Pick: any place that is not home.
3. Whether places from a trip become one question ("You were in Lisbon Nov 3
   to 7. Name the places?"). Pick: one each for now.
4. Whether "Something else marks it" also counts messages sent from there.
   Pick: no; photos and calendar only, since both carry a time and a place.

## Who it serves

Quantified self: the places with the most hours are named first, so the hours
in your days and charts are right sooner. Narrative seeker: a single visit
that mattered is asked about. Recovery: no pile and no count of what is left.
Data sovereign: each question says which test it passed. Tech prosumer: one
map, one callout, one tap.

## Related

The standing queue once planned for what your server does not know is
archived ([narrative-resolution-plan.md](../archive/narrative-resolution-plan.md)).
[inbox-list-plan.md](inbox-list-plan.md) and
[inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md) cover the Inbox,
where these questions are listed.
