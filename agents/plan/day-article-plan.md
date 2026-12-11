# Day article: a page written from the day's own data

Status: **Partly built.** Slices 1, 2 and 5 are built, and the Mac half of
slice 4. Open: slice 3 (backfill), the photo figure, and the items under
"Open". Spiked end to end 2026-09-24 → 09-28. It replaced the narration half
of `api/day_summary.rs`; segmentation (the timeline) stays.

**Redesigned 2026-10-06 and 2026-10-07**, each time from a mockup the owner
approved in review. Gone: the fact strip, the Notes dropdown, the dateline's
"heard N of 24 hours" bar, the Dayline's Sleep and Autonomic modes, Data's AI
Chats and Metadata sections, and the Article/Data transition.

**Redesigned 2026-11-30** from a Design canvas the owner worked through: one
reading column, the day from midnight to midnight, and the way to the records
under the story. Gone: the numbers strip (DayNumbers), the Article | Data
switch, the lane chart (DaylineChart), the margin's "Nothing recorded" marks,
and the weekly picture inside a section, which gave way to a cover for each
day.

## Why

The day article was written from the segmenter's event summaries: transcript →
5-minute summary → a capped session rollup → a 1–3 sentence event summary →
the narrator. Four lossy hops, each told to be "factual", so each removed what
made the day matter, and the page read as a list of apps, messages and
errands.

The model judges what was significant; we compute no score for it. Our work is
choosing what the model reads and the prompt it reads it with.

## What the spike established

- **The writer reads the day's data directly.** Full transcripts with silence
  dropped, messages grouped by conversation, the owner's own words, the day's
  people as the wiki knows them, the owner's narrative identity, the pages for
  the days before, and an explicit list of hours with no recording.
- **Previous days' pages provide continuity.** Narrating oldest first, with
  the previous days' new pages as context, was the change that improved
  quality the most. It let a page name what a day was about when that day's
  audio never said it.
- **Every sentence cites its evidence**, and a light checker deletes sentences
  their evidence does not support. Tagging plus deletion made weak writers
  produce short pages where they had produced wrong ones.
- **Do not over-verify.** A strict checker plus repair plus "every
  conversation gets a clause" produced an accurate list of events and an
  unreadable page. The light check stayed and the strict one went.
- **Model.** A bake-off of 14 models with zero data retention enforced picked
  the everyday slot's default for the price, about $0.06–0.15 a day. The
  strongest model was best at about 3× the cost, and one model invented and
  ignored the discretion rule. The writer is on the Standard slot.
- **Code computes facts; the writer does not state them.** In the spike a
  "first time at a place" claim was false and a weather claim contradicted the
  station's record. Anything stated as a fact about the day comes from code.

## What is built

| What | Where |
|---|---|
| The pipeline: assemble, scout (Lite), write (Standard), check (Lite), names, figures, render. Its header describes each step | `api/day_article.rs`; `narrate_day` in `api/day_summary.rs`; prompts in `skills/day-summary-eod/references/` |
| Short pages: a day with no recorded conversation gets the Abstract and one paragraph, and skips the check call | `api/day_article.rs` |
| The catch-up queue narrates oldest first, within `CATCHUP_HORIZON_DAYS` | `api/day_summary.rs` |
| Rewrite this page | `day_summary::rewrite_day_page`, `POST /api/wiki/day/:date/rewrite`, `api/day_rewrites.rs`, `lib/wiki/dayRewrite.ts` |
| Remove a day's page, put it back, or have it written again | `server/api/deletions.rs`, `day_summary::write_again_*` |
| The writer's quote or exchange, kept only when the record has it word for word | `day_article::take_figure`, `verify_figure` |
| The route, when the day travelled | `day_article::route_moment`, `lib/wiki/dayRoute.ts` |
| The day's cover, painted on the Image slot and drawn as a card beside the title | `api/day_picture.rs`, `DayPictureCard.svelte` |
| The page: the story sentence by sentence beside its margin, the day hour by hour, the records as a second view | `DayPage.svelte`, `DayArticleBody`, `DayInline`, `DayCard`, `DayHours`, `DayFigure`, `DayPlaces`, `EventTimeline` |
| Evidence on click: the source's own words, with the words the sentence shares marked | `RecordCard`, `lib/wiki/recordWords.ts` |
| The margin's firsts ("First visit in your record") and section times, all from code | `wiki::day_firsts`, `placeMarks` in `lib/wiki/dayArticle.ts`, `day_article::render` |
| The person card, computed as of that day | `wiki::person_gloss`, `DayGloss` |
| Your notes in your own handwriting, anchored to a sentence's words so they survive a rewrite | `wiki_notes.anchor` (0046), `DayHand`, `lib/wiki/dayNotes.ts` |
| The veil: a per-device setting that hides names, marked phrases and sentences about sensitive matters | `stores/veil.svelte.ts`, `sensitiveSentence` |
| Similar days | `day_article::similar_days` |
| The Mac sends message image attachments | `apps/mac-source/Policy/AttachmentPolicy.swift`, `skills/mac-ingest/src/attachments.rs` |

A note about the whole day ("Write a note") is a toolbar button in the
committed page. An uncommitted change on `wave` on 2026-12-01 removes that
button and Edit; notes written from a sentence's card stay.

## The format

The article is one page of markdown from its writers, and a block page once
opened ("Articles" in [build/document.md](../build/document.md)). Its export,
`app_pages.content`, writes these shapes back:

- GFM footnotes whose labels carry the kind: `[^ev-3]` is evidence and holds a
  ref to the record; `[^cx-1]` is context, such as a section's span of time.
- A figure is a fenced block of `key: value` lines at the end of the section
  that covers its time:

  ````md
  ```figure
  kind: quote
  text: Did you get home safe?
  who: Nick
  ref: data_communication_message:<id>
  time: 9:44 PM
  ```
  ````

  Kinds: `quote` (`text`, `who`, `ref`, `time`), `thread` (`refs`,
  comma-separated `table:id`), `route` (none), `picture` (`src`, `caption`,
  `style`, `time`, and `ground: clear` for a cut-out cover).
- Collections (questions asked, songs, purchases) are tables in the prose,
  written by the writer.

## Rules the built code keeps

**Saving.** `save_day_article` writes only a page nobody has written in and
nobody has opened. It keeps a page whose upkeep is off, one with a human edit,
and one with a CRDT. Narration checks the same guards before the writer runs,
so a refusal costs no model call. A page lands in one transaction with its
edition (`machine_text`) and the day's `narrated_at`.

**Rewrite this page.**

- One writer per day: narration and the rewrite take an advisory lock on the
  date (`try_lock_day`). The lock prevents paying for the same day twice. It
  does not protect pages; the save guards and the CRDT's staleness check do.
- The request returns at once and a task does the work. A restart forgets the
  status board, and an interrupted rewrite is not resumed, because resuming
  would pay again.
- Only the writer has a time limit (`REWRITE_TIME_LIMIT`, 20 minutes). Once a
  draft exists the write runs to the end, since stopping partway could leave
  the page changed in open editors and not saved.
- A page that may contain the owner's words is rewritten only when they agree
  to replace them (`needs_consent`).
- The page is kept as a restore point, then replaced through the server's own
  `YjsState` so open editors receive it. History shows one entry whose undo
  puts the old page back. A rewrite keeps the cover (`carry_pictures`).

**Figures.** By default a page has none. It carries at most the writer's one
quote or exchange, the route, and the cover.

- A quote comes from a light moment, the owner's own words first, and never
  from a hard conversation, where other people are paraphrased.
- A recording's quote is attributed "In a recording", because recordings do
  not say which voice is the owner's.
- Nothing draws a route without location data.

**The cover.**

- Only what an image model can draw truthfully. Never a particular person, a
  home, a medical place or a workplace, and nothing from a hard part of the
  day. People appear only as small figures with no faces. A typed subject that
  names a person is refused before any call (`not_paintable`).
- A day that offers nothing gets no cover. There is no fallback subject.
- The director reads the last month's covers, and code refuses a repeat
  (`stale`).
- A picture costs about $0.067 and takes about twenty seconds. The daily tick
  paints at most three finished days, stops at the first failure, and is off
  in a dev checkout unless `VIRTUES_DAY_PICTURES=1`.
- A picture never makes a page look edited by its owner: the edition takes the
  picture only when the page equals it.

**The segmenter's words** (`SEGMENT_PROMPT`). The owner is "you" and never a
companion. A label names a person only where the data places them. A summary
never gives distances, speeds, coordinates, message counts, silence or ambient
noise. The event labels are the weakest data on the page.

## Open

- **Slice 3: backfill.** Narrate the last three weeks once, oldest first, then
  re-embed all of it together for the novelty index. The embedding detects the
  writer's style, so a mixed corpus would mark every new day as novel.
- **Re-narrating after a rewrite.** A rewritten day's next three pages keep
  what they read of the old one. Not built.
- **The photo figure** (the rest of slice 4): only with words attached (sent
  with a caption, replied to, talked about). No `photo` figure kind was found
  in the code. iOS cannot read iMessage.
- **Notes.** Nothing reads a day's notes yet. Feeding them to the writer is
  open.
- **Re-segmenting the backlog.** Days segmented before the current prompt keep
  their old words until this runs:
  `virtues day-summary --segment-only --from YYYY-MM-DD --to YYYY-MM-DD`.
- **Places on the page.** A stop nobody named reads "Unnamed place", and the
  dateline carries no place.
- **Numbers on the page.** The strip of pinned measures was removed on
  2026-11-30 until the measures are right. The server's
  `/api/wiki/day/:date/measures` route is still there.
- **The chaos/order mark** (slice 5) is not built.
- **Later:** a cheap scout with `sql_query` (at most 5 queries, the query
  saved with the figure) may propose a comparison against the owner's own
  baseline. It must never make a causal claim.

## Rejected

- On the page: a coverage chart as the figure, a sky ribbon, and a month of
  dots, which showed nothing because there was data every day.
- 2026-10-07, in the redesign's mockup: a painting as the page's header, and a
  symbolic ink tailpiece at the page's end.
- A strict checker with a repair pass (above).

## Tabled: a replay of the day's moment

A small illustrated replay of one notable moment, anchored to the recording or
message it came from, with the source quoted beside it. Four spikes on
2026-09-29 established:

- **Data figures as HTML are cheap and reliable and look like data-science
  charts.** The Lite slot wrote working figures at about $0.002 each against
  about $0.058 on the everyday slot, when the host sets the data from
  read-only queries and the model writes only the view. Both turned "a route"
  into distance over time unless the brief named the form.
- **A scene script for an engine works better than having the model draw.**
  Lite writes a script in a fixed vocabulary for about $0.0003 and an engine
  acts it out. Scripts were thin, and one stated a joke as fact in the
  caption, so captions need the sentence check.
- **Pixel art and vector puppetry do not fit the product's look.**
- **Painted stills came closest:** usable on the first try at $0.067 and about
  12 s, and the page can animate them at no cost. They invent the
  surroundings, so a real reference photo of recurring people and pets is the
  next step.
- **Video: only one video model met the zero-data-retention requirement** on
  the gateway (Veo 3.1 Lite: 4 s at 720p, $0.12, about 40 s). It refused one
  scene on moderation grounds without a reason.

Open before resuming: a visual style that is clearly Virtues' own, a cast that
stays recognizable across days, and whether a replay is daily or only when the
day has a picturable moment.

## Slices

1. **Built.** Backend: assembly, prompt, check, names, marginalia, the
   oldest-first queue.
2. **Built.** Frontend: the story and its records, the margin, the cards,
   figures.
3. Backfill three weeks on a server, re-embed.
4. Mac attachments upload: **built.** Photo figure: open.
5. **Built:** the veil and Similar days. The chaos/order mark is not built.

Delete this plan when slice 5 ships. What survives is a record and a manual
page.
