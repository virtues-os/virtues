# Day cover: the object from the main moment

**Status:** Open. Slice 1 is built on wave (painter wording, declines that
expire), not yet in a release. Directions agreed with the owner on
2026-12-09; three decisions below are still open.

The day's cover is the oil band at the head of a day page
(`virtues-core/src/api/day_picture.rs`, whose header describes today's
pipeline). This plan changes what the cover shows, how the painter is asked
for it, and how a pet or a place gets its likeness.

## Who it serves

- **Narrative seeker:** the cover shows the thing the page's first moment
  turned on, so the picture and the story agree.
- **Quantified self:** the light comes from the day's real weather and the
  moment's time of day.
- **Tech prosumer:** covers that differ day to day, with your own pet
  painted as your pet.
- **Recovery:** unchanged. No alcohol, tobacco or medicine on any cover.
- **Data sovereign:** unchanged. Only text reaches the image model, never a
  photo.

## Why the covers are vague today

- The scout's subjects (`Seen`, kept in `wiki_days.picture_subjects`) are a
  list apart from the page's moments, so a cover can show something true
  that the page never mentions.
- The scout's looks are stock. The work desk is described the same way on
  most days, and the outing, work and city kinds fit any day.
- Code adds stock settings from cue words (`SETTINGS`: a flight gives an
  airport gate, rain gives a rainy street), which repeat across days.
- The painter's `MOOD` asks for a small subject in a wide, empty view. The
  owner on a side-by-side trial: "the left feels minimal / backrooms imo".
- A pet has no likeness. The scout writes "a large dog" when the record
  knows the breed.

## What the owner decided on 2026-12-09

- The cover is the object from the main moment: "great init: The object
  from the main moment".
- The owner's photos are not a cover source: "photos can be inner-page
  figures and things, not for the cover imo".
- The day's place in its weather is "very very distant fallback imo, this
  could get very same-y".
- The close painting beats the spare one (quoted above).

## The cover's subject, in order

1. The object the main moment turned on: a dish, a game, an object, a pet,
   the symbol of an occasion.
2. The object of the next moment, and so on through the moments.
3. A named public place the person was at that day.
4. Last resort, possibly never built: the day's place in that day's
   weather.

A day where none of these passes the checks gets no cover. The owner can
still paint any day from the day page's menu.

## Changes, part by part

| Part | Today | Change |
|---|---|---|
| Scout (`skills/day-summary-eod/references/scout.md`, `Brief.pictures` in `api/day_article.rs`) | 3 to 5 subjects from the whole day; nine kinds; stock looks | One object for each moment, in moment order, with the moment's time. The look names two or three specific details the record gives: a color, a material, a state. Drop the `outing`, `work` and `city` kinds. |
| Candidates in code (`candidates()`, `SETTINGS`) | Places the page names, plus stock settings from cue words | Keep named public places. Delete `SETTINGS` and the cue matching. |
| Director (`DIRECTOR_PROMPT`) | Chooses thing, then place, then outing or work, then city | The order above. See decision 1. |
| Checks (`check_pick`, `stale`, `GENERAL_KINDS`) | No person, home or medical place; no recent subject; a gap rule for general kinds | Same, with `GENERAL_KINDS` reduced to what still exists. A pet passes the person check (see "Likeness"). |
| Painter (`MOOD`, `light_from`) | Small subject in empty space; light from the weather code | The wording below. The moment's time of day joins the weather in the light. |
| Tick | Hourly since 027397f2c; a declined page is not asked again until its text changes or the server restarts | Expire a decline after a day, so one null answer does not cost a day its cover. |

### The painter's wording

Trialed on 2026-12-09 on the Image slot's model at 1792x768, three rounds over
six kinds of day. This round was the best: little clutter, a light palette,
and a different place on every day. It replaces `MOOD`:

> It should feel like the quiet of a morning: light, calm and refreshing.
> The subject is close and large, in the middle of the picture, painted in
> loving detail: its materials, its colors, the small marks of use. With it
> are only two or three ordinary things that were there, and behind it the
> place it was in, as the picture describes it, softer and simpler. Never
> invent a view through a window, a sea, a harbor or a distant town. Keep
> the whole palette light and airy, even indoors and in the evening; the
> calm comes from that light.

Two faults remained in the trial. The model still put a view through a
window into two of six pictures, and it painted one picture with a seam
across the background. The window view is better fixed in the scene: when
the scene says what is behind the subject, the painter does not invent it.
A seam is a one-off fault of the model; the menu's repaint covers it.

## Likeness for pets and places

A pet or a place gets one line on its page saying how it looks, written once
and read by every cover that shows it. The painter has never seen your dog
or the café you go to, so this line is the only way to get a likeness.

- **Pets are people rows.** The ontology makes a pet a row in `wiki_people`.
  Nothing marks such a row as a pet: `relationship_category` is a free-text
  relation, and on one live box it was empty on every row.
- **The person check would refuse a pet.** `day_names` builds the cover's
  deny list from `wiki_people`. A pet with a row would be refused as a
  person. The check has to skip rows marked as pets.
- **The line's source.** A first draft comes from the record: messages that
  name the breed or color, or the description of a favorited photo. You
  can edit it on the page. A line you wrote is never replaced.
- **How it reaches the painter.** When the chosen subject is a pet or place
  that has a line, the scout's look is replaced by that line, word for word.
- **People never.** No likeness of a person on a cover, from any source.

An example of the line, invented: "a black Labrador with a grey muzzle and a
red collar".

## Decisions still open

1. **Keep the director or let the scout choose.** Once the scout lists
   objects in moment order, the director mostly takes the first. Letting
   the scout write the scene and label too removes one Lite call, the
   candidate code and most of the retry logic. The label then comes from
   the moment instead of the finished page. Recommendation: let the scout
   choose, and keep code's checks and the move to the next moment on a
   refusal.
2. **How a row is marked as a pet.** An `is_pet` boolean on `wiki_people`
   (a migration, and `is_` per `.claude/rules/columns.md`), or a value in
   `relationship_category`. Recommendation: `is_pet`, since
   `relationship_category` is free text other code reads.
3. **Where the appearance line lives.** A column (`appearance` on
   `wiki_people` and `wiki_places`) or a line in the page's own text.
   Recommendation: a column, so the painter reads it without parsing the
   page, shown and edited on the page like other fields.

## Slices

1. **Painter wording and decline expiry.** Built: `MOOD` holds the wording
   above, and the tick asks about a declined page again after `DECLINE_FOR`
   (a day). Judge it on the next covers after a release.
2. **Object from the main moment.** The scout's per-moment objects, the
   kinds trimmed, `SETTINGS` deleted, the director's order (or its removal,
   per decision 1), and the time of day in the light. Tests for kinds and
   settings in `day_picture.rs` change with it.
3. **Pets.** The pet marker, the person check skipping it, and the pet's
   appearance line.
4. **Places.** The appearance line on place pages.
5. **Last resort.** The day's place in its weather, only if days without a
   cover turn out common.

When this ships, `agents/build/the-day.md` and the header of
`day_picture.rs` describe the new cover, and this plan is deleted.
