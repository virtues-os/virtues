# Cycle tracking

**Status:** Slices 1–3 are built and released (migration 0053 is in `v0.1.1`)
and have never run on a real device. The phone has a Cycle stream gated on the
box's `api_version` 5, and the Cycle row stays off the device screen until the
box can show cycles (`CYCLE_ROOM_BOX_API` in `MobileDeviceScreen.svelte` is
unset). Slices 4–6 are open.

This plan covers the owner's menstrual cycle, read from Apple Health. The box
stores the samples exactly as Health stores them. Cycles, predictions, windows
and estimates come later as transforms over those rows, which can be rebuilt
whenever a method changes.

## What Apple exposes

Apple Health computes period predictions, a fertile window and a retrospective
ovulation estimate from wrist temperature. **The owner has no route to any of
them**, as of the iOS 26.5 SDK: no HealthKit identifier (forum threads 699293,
725445 and 749026 got no answer), Shortcuts reads only HealthKit,
privacy.apple.com cannot decrypt Health, the EU DMA transfer API covers App
Store data only, and the EU Data Act excludes data derived "through
proprietary and complex algorithms".

Everything the owner logs is readable, as is every sensor input, including
the nightly `appleSleepingWristTemperature` (absolute °C; Apple's baseline is
not exposed). HealthKit has no type for the usual cycle length typed in at
setup, a pregnancy's due date or the Cycle Tracking settings.

## Decisions

- **Raw tables, transforms later.** `data_health_cycle_log`,
  `data_health_symptom` and `data_health_wrist_temperature`. A cycle is not a
  HealthKit object, so it is never stored as a row of its own.
- **Store calendar days as well as instants.** The phone sends local calendar
  dates. Converting a UTC midnight on the box puts an entry logged while
  travelling on the wrong day.
- **Request as few types as possible.** Never request sexual activity,
  pregnancy tests or progesterone tests, so they never leave the phone.
  Pregnancy and lactation wait for a second switch (slice 6): they are the
  most dangerous rows to store if a box is seized.
- **The assistant can read these tables.** They first shipped unread until
  the owner turned access on. On 2026-11-18 the owner removed every per-kind
  reading switch (`f6111e7a8`): `ensure_skill_db_grants`
  (`virtues-core/src/server/skill_views.rs`) grants `virtues_view_reader` every
  `data_` table, and its test checks that `data_health_cycle_log` is
  readable. The three tables still have no lane, day source, embedding or
  SQL catalog entry, so nothing points a model at them.
- **Never present it as contraception.** Apple's instructions say not to use
  Cycle Tracking as birth control, and we follow that.

## Traps

- **The ingest validates before it inserts** (`skills/ios-ingest/src/healthkit.rs`).
  A row that reached a CHECK constraint would fail the whole batch, and the
  phone retries a failed batch forever
  ([ios-durability-plan.md](ios-durability-plan.md)).
- **A phone that outruns its box loses data.** An older box logs an unknown
  `metric_type` and drops it while the phone's anchor advances. The Enable
  button is disabled until the box reports `api_version` 5. Deletions are not
  gated, so a box below 5 loses them.
- **A deletion cannot reuse the sample's id**, because the outbox ignores an
  id it has already queued. The phone sends `id: "deleted:<uuid>"`.
- **A logged day is an instant at local noon.** Cycle samples arrive with
  `startDate == endDate` at 12:00 local, so the phone's calendar day is the
  only safe day key.
- **Apple's setup writes samples.** The "last period" and "usually lasts"
  answers become one `unspecified` flow sample per day, with the cycle-start
  flag on the first.
- **A running factor ends at `distantFuture`.** The phone sends it with no
  end, and the box stores an open interval.
- **Symptoms logged from Cycle Tracking carry no severity.** Zero means
  unspecified.
- **`is_cycle_start` is stored and not trusted.** Other apps set it
  inconsistently.

## Slices

1. **Box, raw streams.** Built: migration 0053, the `cycle`, `symptom` and
   `wrist_temperature` arms in `skills/ios-ingest/src/healthkit.rs`, and the
   registry entries in `crates/virtues-registry/src/record_types.rs`.
2. **Health deletions, all types.** Built: migration 0054. `ios_ingest`
   tombstones the `source_stream_id` on every HealthKit table
   (`deleted_at_source`), and every health reader skips tombstones.
3. **Phone.** Built: a Cycle stream whose Enable button calls
   `plugin:health|enable_cycle`, which shows a Health sheet for the cycle
   types only and reads full history. Wrist temperature's `local_start_date`
   is the start minus 12 hours, so a night that starts after midnight counts
   as the night before.
4. **Check.** The Simulator run is done (iOS 26.5, 2026-10-17). Left for a
   real device: wrist temperature from a watch (one sample per night, and
   what its `startDate` means), whether `export.xml` or the Cycle History PDF
   contains Apple's estimates, and Sync now for a cycle-only opt-in, whose
   fix is type-checked and not run.
5. **Transforms and screens**, below. The Cycle room raises the box's
   `api_version`, and the same change sets `CYCLE_ROOM_BOX_API` to that
   number, which puts the Cycle row back on the phone.
6. **Later.** Pregnancy and lactation behind their own switch, an Apple
   Health `export.zip` import, and in-app logging into the same tables with
   `source_provider = 'virtues'`.

## Transforms and screens (slice 5)

**Cycles** are a view, `data_health_cycle`:

1. A bleed day is a `flow` day whose value is not `none`, with every day of a
   spanning sample expanded. Spotting never counts.
2. Bleed days within 2 days of each other form one bleed.
3. A bleed that starts 10 or more days after the previous period's start
   opens a period; anything sooner is intermenstrual bleeding. This is Clue's
   rule. Comparing against the previous accepted start needs a recursive CTE.
4. A cycle runs from one period start to the day before the next.

**Estimates** go in `data_health_cycle_estimate`, apart from what was logged,
with the method and its version on every row. A core module beside
`dayline/sleep.rs` rebuilds them whole.

- **Ovulation.** A temperature shift: 3 consecutive nights each above the max
  of the previous 6, with a mean at least 0.2 °C over the 6-night baseline.
  Ovulation is the night before the first high one. With no shift there is
  no estimate, which Apple also reports in about 29% of cycles.
- **Next period.** With an ovulation estimate, take it plus the owner's
  median luteal length. Otherwise take the median of the last 6 eligible
  cycles, shown as a range, and only once there are 3.
- **Fertile window.** Apple's published method: 6 days ending 13 days before
  the predicted start, shifted so a logged LH surge is day 5. Off by default,
  and labeled for trying to conceive.

**Accuracy target**, from Human Reproduction 40(3):469 (2025,
doi:10.1093/humrep/deaf005), 889 cycles confirmed by LH tests:

| Estimate | MAE | Within the window |
|---|---|---|
| Ovulation, completed cycle | 1.22 d | 89% within ±2 d |
| Ovulation, ongoing cycle | 1.59 d | 80% within ±2 d |
| Next period | 1.65 d | 89% within ±3 d |

We measure ours per owner against their own LH tests and show the result.
Never claim Apple equivalence.

**Screens.** A Cycle room with one row per cycle, aligned on day 1, each row a
strip of days marked by phase. A day-page margin line. Settings switches. Copy
says "cycle", "period" and "spotting", and never "late", "abnormal" or
"women's health".
