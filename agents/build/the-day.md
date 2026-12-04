# The Day Page

The day page is an account of one day that your server writes and you read,
usually in the evening. It serves the narrative seeker first (the story) and
the quantified self second (the day line and the records). The component is
`apps/web/src/lib/components/wiki/DayPage.svelte`.

## The Four Questions

The page was designed around four questions about one day. They are at
different stages.

| # | Question | Status |
|---|---|---|
| Q1 | **Coverage.** How complete is the day's data? | Not built. No data-quality rating is written or shown, and there is no W6H on the page. The only gate is `day_summary::day_has_enough_to_segment`, which keeps a sparse day from being segmented or narrated. |
| Q2 | **Entropy.** How ordered or unusual was the day? | Built per event: `novelty_z` and `local_novelty_z` on `wiki_events`. There is no cross-day score; `chaos_score` no longer exists. |
| Q3 | **Narrative shape.** What happened through the day? | Built: the story, the day line and the event timeline. |
| Q4 | **Alignment.** Does the day's shape suit who you want to become? | Not built. See [Alignment is not built](#alignment-is-not-built). |

Q3 is a timeline and has no arc, because a day has no single vertical
measure (importance, heart rate, energy). The order of events along the
clock is the shape.

## What the page shows

From top to bottom:

- **The cover**, when your server has painted the day: a band across the top
  with its caption. See [The cover picture](#the-cover-picture).
- **The date**, with the year and the weather under it, and a date picker.
- **The story** in a reading column, with its margin to the right
  (`DayArticleBody.svelte`). See [The story](#the-story).
- **The day line**, headed "The day, hour by hour". See
  [The day line](#the-day-line).
- **The days on either side**, each with its cover shown small.

**The records are a second view of the same page.** "See all records" opens
it, and so does a sentence's source, on its own record; Back returns to the
story. It has three sections, headed in sentence case:

- **Places**, only when the day has location: the stops on a strip and the
  map (`DayPlaces.svelte`).
- **Event timeline** (`EventTimeline.svelte`): time, label, duration, the
  event's people, and its place when the place has a real name. An unknown
  stretch reads "Not recorded". The event furthest from your usual carries
  "Most unlike your usual" when its score is at least `UNLIKE_USUAL_Z`
  (`lib/wiki/dayLine.ts`).
- **Record types**: every record of the day in one table, all record types
  in time order, with a chip per record type and its count to filter by.

There is no Metadata section.

**Today, before the day ends**, the story's place reads "Your day is still
in progress. Your server writes its page after it ends." The day line and
the records show the day so far. Nothing is projected past now, and no
partial summary is written.

The ⋯ menu holds the day's actions. "Rewrite this page" keeps the current
page in History and asks before replacing changes you made
(`lib/wiki/dayRewrite.ts`).

Not built, and not planned: a journal section on the day page, a
time-proportional vertical strip with a detail panel, inline event editing
and "+" to add an event, a scrubber that moves a dot on the map, a radar of
user-defined dimensions, a topology view, and a periodic "wrapped"
reflection. `wiki_events.user_hidden` exists and is read, but nothing writes
it; do not wire a hide control until hiding is recoverable in the UI.

## The story

The story is the day's article. `virtues-core/src/api/day_article.rs`
assembles the day, a scout chooses the page's size and its moments, a writer
writes from that brief, and code checks the result. The prompts are in
`skills/day-summary-eod/references/` (`scout.md`, `writer.md`), and they are
the rules for the story's voice and length. The design and its open work are
in [day-article-plan.md](../plan/day-article-plan.md); the document format is
"Articles" in [document.md](document.md#articles).

Rules a change to the writer or its checks must keep:

- **Every sentence rests on evidence.** Each ends with the time of the
  passage it rests on, which becomes a footnote the page opens as a card.
- **An unsupported sentence is deleted, never repaired.** Repairing turned
  pages into inventories.
- **A person named on the page is in the day's people or in the day's
  records**, or the sentence goes.
- **No invented detail.** A detail goes on the page only if a passage has
  it, and that includes sensory detail.
- **No claims about what something meant.** The writer never joins two
  things as cause and effect unless the passages do, and never assigns a
  feeling nobody voiced.
- **No step-by-step retelling.** The page says what came of a conversation.
- **A figure is kept only if the records have it word for word.**

## The cover picture

`virtues-core/src/api/day_picture.rs` paints one picture for a finished day
and sets it into the page as a `figure` block after the Abstract. The page
draws that figure as the cover band above the title.

- **Subjects.** Only what an image model can draw truthfully and what
  belongs to this day: something the scout saw in the records, a public
  place, a generic setting the page's words cue, or something in the page's
  own words.
- **Never** a particular person, a home or a medical place, and nothing from
  a hard part of the day. No veiled matter reaches the painter or the
  caption.
- **A day that offers nothing gets no cover.** There is no fallback subject.
- **Covers do not repeat.** The director reads the last 30 days of covers,
  and code refuses a subject one of them shows (`stale`).
- **A failed check is asked once more**, told why. A second failure means
  nothing is painted.
- **Style** is your choice, `day_pictures` in the assistant profile's
  `ui_preferences`: watercolor when unset, or oil, pencil, gouache, or off.
- **When.** A daily tick paints the last finished days that have a page and
  no cover, at most `MAX_DAYS_ASKED` a tick within `LOOKBACK_DAYS`, which
  bounds what a run of failures can cost. "Paint this day" in the ⋯ menu
  paints again over a cover the page has.
- The director runs on the Lite slot and the painter on the Image slot. No
  model id appears in code.

On 2026-10-07 the owner decided against a header picture, after a painting
at the head of the page was tried in a specimen, and for a picture about
once a week set into its section. The code has since moved to a daily cover
above the title; a picture inside a section is an older page's and is still
drawn where it sits. This document has no dated decision for that change.

The earlier design, a pencil-sketch chapter header generated nightly from
the day's highest-novelty noun with a prompt you could edit, is not built.

## The day line

One instrument with no modes: no pills, no Sleep or Autonomic view, no
"heard N of 24 hours" bar, and no coverage lanes. It is
`DayHours.svelte` with rows from `lib/wiki/dayHours.ts`, drawn by the chart
kit's `dayline` mark (`chat/show/marks/dayline.js`), the same mark a chat
reply draws.

- **The day's own clock** runs across, midnight to midnight, read as the
  clock wrote it. An event that began the day before or runs past midnight
  is cut to the day.
- **Each known event is a stretch** from its start to its end. Travel is a
  thin line. An unknown stretch stays bare track, and a hidden event is left
  out.
- **The readout** gives the time recorded and the time with nothing
  recorded, or the stretch the pointer or the arrow keys rest on. On today
  the hours still to come are not counted as unrecorded.
- **"Show it as a list"** opens the same stretches as rows, with the
  unrecorded hours named. A day with more stretches than
  `DAYLINE_MAX_ROWS` (60) shows the list alone.
- **The map of the day** sits under the day line on every day with
  location (`DayRouteMaps.svelte`, from `lib/wiki/dayRoute.ts`): the day's
  city, a second map beside it on a day with a long move, and a dashed line
  where the phone went quiet. It pans and zooms with a mouse and stays still
  under a finger. A day with no location has no map. It is the page's one
  map of the day: the story carries no route figure, and a `route` figure
  on an older page draws nothing.
- **With names hidden** the chart, the list and the map are blurred and inert.
- **Novelty is not drawn here.** The event
  timeline badges the event furthest from your usual. Sleep, heart rate and
  `autonomic_z` are drawn nowhere.

## Dayline Scoring: Novelty + Autonomic

Each event can carry two kinds of score. Novelty says how unusual the
event's content was. Autonomic says how your heart rate during it compared
with similar past events. The intended reading is the pair: a routine event
with an unusual body response is something neither a wearable nor a log
shows alone. Nothing on the page draws or flags that pairing yet.

The end-of-day skill (`skills/day-summary-eod/src/main.rs`) runs the steps in
this order, and each is re-runnable over history because every value is a
function of the records and the event's own window:

```
1. data_health_heart_rate has the raw heart-rate samples
2. segment the day -> wiki_events (boundaries, summaries)
3. annotate wiki_events.avg_hr from HR data in event window (dayline/annotate.rs)
4. novelty  -> novelty_z, local_novelty_z   (dayline/novelty.rs)
5. autonomic -> hr_z, autonomic_z           (dayline/autonomic_scoring.rs)
```

Annotation must run after segmentation, which deletes and re-creates every
auto event, and after the sleep resolver, so the sleep event is annotated
too. Autonomic scoring reads `avg_hr`, so a scorer without the annotation
step produces no scores for anyone.

### Novelty signal

`dayline/novelty.rs` embeds each event's summary through the server's
embedding endpoint and writes two scores against a baseline of recent
events.

| Column | Method | Question |
|---|---|---|
| `novelty_z` | cosine distance from a weighted centroid of the baseline | "Is this rare in my life at all?" |
| `local_novelty_z` | a Local Outlier Factor over the same baseline, on the same sigma axis | "Is this off-pattern for its kind?" |

- **The two are never blended or stored as one number.** A single score is
  derived on read: `usualScore` takes the local score when there is one,
  else the global one, so every view agrees on which event stood out.
- **Baseline weighting is continuous.** Each neighbor's weight is
  exponential recency decay (`TIME_HALF_LIFE_DAYS`) times von Mises kernels
  on hour of day and weekday. There is no hard window and no same-weekday
  multiplier; `QUERY_HORIZON_DAYS` and `MAX_BASELINE_EVENTS` only bound the
  read.
- **Below `MIN_BASELINE_DAYS` (3) distinct baseline days the scores are
  NULL.** A missing measurement is never shown as a score.
- `novelty_z` is not clamped. The guard on the local score must never bind
  in practice: a clamp that binds often puts many events at one maximum,
  and then nothing can be ranked.

### Autonomic signal

`dayline/autonomic_scoring.rs` scores an event that has `avg_hr` against
past non-sleep events that have it, from the 84 days before.

```
weight      = embedding_similarity x recency
expected_hr = sum(weight_i x hr_i) / sum(weight_i)
expected_sd = sqrt(sum(weight_i x (hr_i - expected_hr)^2) / sum(weight_i))
hr_z        = (event_hr - expected_hr) / expected_sd
```

- **Similarity** is a Gaussian kernel on embedding distance
  (`SIMILARITY_BANDWIDTH`), so a run is compared with other runs and a
  meeting with other meetings. This is why exercise does not read as an
  outlier, and why a habit such as daily coffee is already in the baseline.
- **Recency** decays with `RECENCY_HALF_LIFE_DAYS` (21), because the body
  changes over weeks.
- **No circadian normalization.** The afternoon dip and the morning are part
  of the signal.
- **No score without history.** The combined weight of similar events must
  reach `MIN_WEIGHTED_EVENTS` (5.0), or the event gets no `autonomic_z`.
- **Gating.** A physical or sedentary event scores `autonomic_z = hr_z`. A
  sleep event scores `-hr_z`. The result is clamped to +/-3 sigma.
- **Above zero is stress** (the body mobilizing more than usual for this
  kind of event) and **below zero is recovery**.

Not built: any HRV term (the `hrv_z` column was dropped; if HRV scoring is
built, the column returns with its writer), discordance flags between heart
rate and HRV, a "calibrating" state for a young baseline, a morning
readiness score, and any view of the autonomic signal. The designed HRV
gating was heart rate alone for physical events, HRV-dominant for sedentary
ones and HRV alone for sleep. Apple Watch HRV is sparse SDNN spot checks
that an app cannot trigger, which is why heart rate is the primary input.

A battery model that charges overnight and drains all day was rejected:
every day produces the same curve, and it reads exercise as depletion.

### Naming

If a view draws the autonomic signal, the line is named "Autonomic" and its
axis reads "Stress" above and "Recovery" below. The column is `autonomic_z`.

### What the autonomic score cannot say

Keep these limits out of any copy or prompt that describes the score:

- It cannot tell excitement from stress. Both raise heart rate, and the
  comparison with similar events does not recover which it was.
- It does not measure mood, attention or cognitive performance.
- A single event's reading is a direction, since wrist heart rate over a
  short window is noisy.
- Comparing physiology across events matched by text embedding has no
  published validation, and reading "routine event, unusual body response"
  as hidden stress is an untested hypothesis. Copy states the measurement
  and leaves the interpretation to you.

The supported background is that people respond to a kind of situation in a
repeatable way (Engel 1960; Lacey & Lacey 1958), that mental effort and
exercise change heart rate and HRV measurably (Taelman et al. 2009; Stanley,
Peake & Buchheit 2013), and that stress follows from demands exceeding
resources (Lazarus & Folkman 1984).

## Alignment is not built

Q4 asks whether the day's shape suits who you want to become. It waits on
four things:

1. A structured narrative identity document anchored to a future date. An
   aspiration with no time horizon cannot be checked.
2. A comparison that handles both structured parts (habits, tasks) and
   unstructured ones (values).
3. A chosen method: similarity between the day's events and the document,
   or a model's judgment, which costs more and varies between runs.
4. Versioned identity documents, so a past day is compared with the version
   current at the time.

When built, it is a layer over the existing day data and replaces nothing.
It must not become a score to keep up, a streak or an overdue alarm.

## Key Files

| File | Role |
|---|---|
| `virtues-core/src/api/day_summary.rs` | Segments the day into events, and decides which days are due |
| `virtues-core/src/api/day_article.rs` | Writes and checks the story |
| `virtues-core/src/api/day_picture.rs` | The cover picture |
| `virtues-core/src/api/wiki.rs` | The day's data API: sources, events |
| `virtues-core/src/dayline/annotate.rs` | Stamps each event from its own time window, `avg_hr` included |
| `virtues-core/src/dayline/novelty.rs` | The two novelty scores |
| `virtues-core/src/dayline/autonomic_scoring.rs` | The autonomic score |
| `skills/day-summary-eod/src/main.rs`, `skills/day-summary-eod/` | The end-of-day run and its prompts |
| `crates/virtues-registry/src/record_types.rs` | The record type registry |
| `apps/web/src/lib/components/wiki/DayPage.svelte` | The page: the story and the day's records |
| `apps/web/src/lib/components/wiki/DayHours.svelte`, `apps/web/src/lib/wiki/dayHours.ts` | The day line and its rows |
| `apps/web/src/lib/components/wiki/EventTimeline.svelte`, `apps/web/src/lib/wiki/dayLine.ts` | The event timeline; `usualScore` |
| `apps/web/src/lib/components/wiki/DayPlaces.svelte` | Places: the stops strip and the map |
| `apps/web/src/lib/wiki/types/day.ts`, `apps/web/src/lib/wiki/api.ts` | Types and the API client |
