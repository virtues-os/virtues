# Day cover: the object from the main moment

**Status:** Open. Slices 1 to 4 are built on wave, not yet in a release:
the painter wording, declines that expire, the scout choosing the cover's
subject, and animals and places with their likeness. Directions agreed
with the owner on 2026-12-09. Slice 5 is left, and may never be needed.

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
- The scout chooses the subject, and the director goes. Asked whether to
  keep the director, the owner picked "Scout chooses (Recommended)".
- An animal is marked with an `is_animal` column on `wiki_people`, the
  owner's pick over `is_pet`: a parent's horse or a neighbor's dog is an
  animal too.
- No column for the likeness: "Id rather not add columns tbh". It is part
  of the article your server writes: "server creates it right? if just a
  part ofthe article body right?"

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
| Candidates in code (`candidates()`, `SETTINGS`) | Places the page names, plus stock settings from cue words | Deleted in slice 2. The scout names a public place as its last picture. |
| Director (`DIRECTOR_PROMPT`) | Chooses thing, then place, then outing or work, then city | Deleted in slice 2. The scout writes each picture's scene and label; code takes the first that passes. |
| Checks (`check_seen`, `stale`) | No person, home or medical place; no recent subject | Same; the gap rule for general kinds is gone with those kinds. An animal passes the person check (see "Likeness"). |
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

## Likeness for animals and places

The painter has never seen your dog or the café you go to, so the subject's
own page is the only way to get a likeness.

- **Animals are people rows, marked.** The ontology makes a pet a row in
  `wiki_people`. `is_animal` (migration 0176) marks it, from the label
  under the name on its page. `day_names` leaves animals out of the
  cover's deny list, and `PageFacts::without_animals` drops an animal's
  name the page links like a person's.
- **The line lives in the article.** The entity brief's section "How an
  animal or a place looks" asks for one plain sentence in the opening
  paragraph, as the record says, or for a well-known public place what
  anyone who went there would see. For a row marked an animal, the wiki
  editor's first write and revisions are told so. You can edit the
  sentence like any sentence of the article, and the editor keeps your
  sentences.
- **How it reaches the painter.** When the cover's subject names an animal,
  or a place with an article (looked up only for a place or a subject you
  typed), one Lite call reads that sentence from the article's opening
  (`likeness`), without the subject's name or anyone else's, and the
  painter is told "How it looks:" after the subject.
- **People never.** No likeness of a person on a cover, from any source.

## Slices

1. **Painter wording and decline expiry.** Built: `MOOD` holds the wording
   above, and the tick asks about a declined page again after `DECLINE_FOR`
   (a day). Judge it on the next covers after a release.
2. **Object from the main moment.** Built: the scout lists up to five
   pictures in the order to try them, each with its time, scene and label,
   and code paints the first that passes its checks. A subject the scout
   kept without words gets them from one Lite call. The director, the page
   candidates, `SETTINGS` and the outing, work and city kinds are deleted.
   The subject's time of day joins the weather in the light. The cover's
   menu offers the day's other subjects with no model call. Judge it on the
   next covers after a release.
3. **Animals.** Built: `is_animal` and its menu on the person page, the
   cover's person check skipping animals, the entity brief's sentence on
   how an animal looks, and the likeness read from the article at paint
   time. An article written before this has no such sentence until the
   editor next revises it or you add one.
4. **Places.** Built: the same sentence in a place's article, read the
   same way when the cover's subject is a place with an article.
5. **Last resort.** The day's place in its weather, only if days without a
   cover turn out common.

When this ships, `agents/build/the-day.md` and the header of
`day_picture.rs` describe the new cover, and this plan is deleted.
