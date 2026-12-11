# The Event Timeline

How a day becomes a gapless sequence of events: the rules the nightly pass
keeps, what is built, and what is not. The code is
`skills/day-summary-eod/src/main.rs` (the chain), `virtues-core/src/api/day_summary.rs`
(the cut), `virtues-core/src/dayline/` (settling and scoring) and
`virtues-core/src/sessionize/` (the rollups).

## The problem

A day is reconstructed from side-effect data: GPS, ambient audio, messages,
calendar, heart rate. Every source is incomplete, out of order or slightly
wrong. A calendar entry says 2:00 and you joined at 2:07. GPS marks you home
200 m early. A recording is stamped when it uploaded. The phone was off for
three hours.

No table contains events. A boundary exists only where several weak signals
agree that something changed, so the pass infers boundaries by combining
sources.

## The nightly pass is the only writer of events

- **There is no hourly agent.** The raw rows are kept, so one pass over the
  finished day, with late uploads in and sleep resolved, always cuts better
  than a pass made during the day. Scores are relative to the whole day and
  to the baseline, so they also need the day to be over.
- **The chain runs once a day, for the day that just ended.** The skill's
  cron fires hourly. Every tick outside the owner's maintenance hour (4am
  local by default) does nothing, except to catch up one older day that was
  missed. A day that fails `MAX_NARRATION_ATTEMPTS` automatic runs is parked
  until an explicit-date run or new evidence.
- **Each step is idempotent and picks up whatever is ready.** Transcription
  and visit resolution run about every 15 minutes, in any order, and the
  nightly chain reads what they have produced. Nothing coordinates them.
- **No model runs on an unfinished day.** During the day, chat's
  circumstances block lists the events today already has, from SQL.
  Not built: a separate live strip of today drawn from visits, calendar and
  sleep.

## The order of the chain

The order is fixed, and `virtues-core/tests/day_pipeline.rs` fails if a
scoring step moves above the cut. The cut deletes and re-inserts every
automatic event, so a score written earlier is written to rows about to be
dropped.

```
0  sessionize audio   sessionize::audio, no model
1  cut the day        segment_day_events, Standard slot, one call
2  sleep              dayline::sleep, from sleep data, no model
2b settle gaps        dayline::gaps, no model
3  annotate           dayline::annotate: average HR, subjects, sources, confidence
4  novelty            dayline::novelty: embeds each event summary
5  autonomic          dayline::autonomic_scoring: needs steps 3 and 4
6  topic and entity   dayline::topic_entity_novelty
7  write the day page api::day_article: Lite scout, Standard writer, Lite check
```

- **The cut skips a day whose sources have not changed.** It compares a
  fingerprint of the day's sources and returns before any model call. A re-cut
  mints new event ids and discards their scores, so it must not happen for
  nothing.
- **The cut replaces events in one transaction.** A failed cut leaves the old
  events standing.
- **The owner's events survive every re-cut.** Only rows with
  `is_user_added = false` are deleted.
- **The day page is written once**, from the day's own records and not from
  the events. A page that is already written, rewritten by the owner, or open
  is left alone. Late evidence never silently rewrites prose the owner may
  have read.

## The cut (the detective)

The code calls the cut "the detective" (`SEGMENT_PROMPT`). It reads a dossier
of the day in time order and returns a JSON array of events with a label, a
summary and topics.

- **The timeline covers 24 hours with no holes.** Where the evidence does not
  support a classification, the span is an `unknown` event. A day that is
  mostly `unknown` with three clear events is more accurate than one padded
  with guesses. Missing evidence cannot be turned into evidence.
- **Boundaries come from agreement between sources.** How many agreeing
  signals are enough is the model's judgement over the dossier, and no fixed
  threshold replaces it.
- **Location visits are the strongest evidence**, because a change of place
  was measured.
- **A calendar entry is a plan.** It never names a stretch by itself. It needs
  a trace that exists only if the owner was there: a visit, movement toward
  it, a purchase, or audio that matches. An uncorroborated entry leaves the
  stretch `unknown`. If a device or a visit puts the owner elsewhere, they did
  not go.
- **The detective never emits sleep.** It leaves the night `unknown` and
  step 2 writes the sleep block from sleep data.
- **Audio sessions are candidate boundaries.** The detective may merge them
  and may not split inside one. Voices are never named: a name heard in a
  recording is someone mentioned.
- **Muted audio is coverage.** It is not evidence and not a gap to explain.
- **A summary never quotes another person's words.**
- **The count follows the evidence.** A full day may have 10 to 16 events and
  a quiet one 3 to 5. The detective does not pad or fragment.
- **Recent context is small.** The detective gets the event labels of the
  three days before. The day-page writer gets up to three recent day pages
  from the last week, and the earlier days that link the same people
  (`api/day_memory.rs`).

Not built: tool calls that let the detective pull raw records for one
ambiguous window. It gets one dossier and makes one call. The dossier carries
message excerpts, not only counts.

## Kinds of block

Each block has exactly one `kind`, a checked column on `wiki_events`:

- **`stay`**: you were somewhere, doing something.
- **`transit`**: you were moving between two places.
- **`sleep`**: the night, from the sleep resolver.
- **`unknown`**: the evidence supports no classification.

`is_unknown`, `is_transit` and `is_sleep` are columns generated from `kind`,
so a block cannot be two kinds. Who touched a block (`is_user_added`,
`is_user_edited`, `user_hidden`) is a separate set of columns.

## Minimum durations

`dayline/gaps.rs` applies these after sleep and before scoring, with no model.
Duration removes noise. It never decides importance.

- **A stay or unknown block needs 15 minutes.** A shorter unknown is absorbed
  into a neighbour. These slivers come from the detective cutting at exact
  data timestamps.
- **A transit needs 3 minutes.** A gap between two different places, compared
  by place id, becomes a transit block labelled with both places. Under
  3 minutes it is visit-boundary noise and is absorbed.
- **A shorter important moment gets no row.** A three-minute call at your desk
  is mentioned inside the block that contains it.

## Kind, confidence and score

- **Kind says what the block was.** It says nothing about importance.
- **Every block is scored the same way.** Never leave a block out of scoring
  for being transit or short. A quiet drive scores low, and a call about the
  budget during the drive scores high, with no special case.
- **A block's title names its most important content**, with mode and place as
  context: "settling the budget with Corvin, on the drive home". Movement is
  the title only when movement is all that happened.
- **`confidence` is `low`, `medium` or `high`, computed without a model**
  (`dayline/annotate.rs`). `unknown` is low, `sleep` is high, `transit` is
  medium. A stay is high when three or more kinds of source have data in its
  window, medium with two, low otherwise. Named buckets are used because a
  1 to 5 number suggests precision that does not exist.
- **The scores are `novelty_z`, `local_novelty_z`, `autonomic_z`, and topic
  and entity novelty.** The two novelty scores are stored separately and never
  blended; a single number is derived on read.
- **Baselines differ by score.** Event novelty weights every earlier event by
  recency and by time of day and weekday, with no hard window, and scores
  nothing until three days exist. Autonomic and topic and entity scoring use
  an 84-day window.
- **Computed novelty runs after the cut**, because it embeds the event
  summary.

Not built:

- **Showing confidence.** No app reads `confidence`. The intent is that a
  low-confidence block is drawn as a guess, that tapping an event shows which
  sources agreed, and that uncertain blocks are offered for correction first.
- **A confidence for the whole day.** `wiki_days.data_quality` has no writer.
- **Drawing by score.** The day page draws events in time order, with transit
  as a thin line and unknown left bare (`apps/web/src/lib/wiki/dayHours.ts`).
  When score-driven drawing is built, `kind` stays a styling hint and never
  filters what is scored or shown large.
- **Place, route and time-of-day novelty.** Scoring embeds the summary text,
  so a first walk somewhere new is caught only when the words say so.

## Audio sessions

Audio arrives as five-minute recorder chunks, hundreds a day, each
transcribed alone. `sessionize::audio` rolls them into sessions before the
detective reads them. It calls no model and gives the same answer every time,
so a re-cut after a deletion costs nothing.

- **A session is a conversation or a quiet stretch.** A conversation is a run
  of speech. It ends when speech stops for 15 minutes, or when you arrive
  somewhere new while speech has paused for 5 minutes, so talking as you walk
  in from the car stays one conversation. A quiet stretch is the recording
  between conversations.
- **A change of subject never ends a conversation.** Subjects are headings
  inside it.
- **Loudness is not read.** It moves inside one conversation and often does
  not move across a silence, so cutting on it kept long silences inside one
  session and split continuous speech (the owner, 2026-11-30: "Go").
- **`speaker_mode` is the most voices any chunk had**: 0 quiet, 1 one voice,
  2 a pair, 3 a group. Raw diarization counts are too noisy to keep. A
  session with one voice throughout is not called a conversation.
- **A long conversation in one place stays one session** until speakers can be
  told apart.
- **Labels come from the session's context.** A recording of a fan is
  correctly titled as a hum on its own. With local time, duration, speakers
  and place, ten quiet hours at home overnight is sleep. The sessionizer
  writes no titles; the day chain labels audio sessions.

## Rollups come first

Raw sensor samples roll up into sessions before anything reasons over them.
Audio becomes sessions, and location points become one visit row per stay,
which a later batch extends instead of duplicating
(`entity_resolution/places.rs`). The detective is only as good as these
inputs.

## Limits this design accepts

- A gap in the evidence stays `unknown`. No change to the pipeline fills it.
- The owner's correction is the best evidence there is, and it is never
  overwritten.
