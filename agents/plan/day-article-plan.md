# Day article: a page written from the day's own data

Status: **Partly built**, unreleased. Slices 1, 2 and 5 are on `wave`
(2549d156, 1c7535e3, 3757013e, f2e2fe26); 3 (backfill) and 4 (photo figure)
are open. Spiked end to end 2026-09-24 → 09-28. Supersedes the narration half
of `api/day_summary.rs`; segmentation (the timeline) stays.

**Redesigned 2026-10-06 and again 2026-10-07**, each time from a mockup
the owner approved in review. What is built is below under "The page",
"Figures" and "Frontend". Gone:
the fact strip, the Notes dropdown, the dateline's "heard N of 24 hours" bar,
the Veil button, the Dayline's Sleep and Autonomic modes, Data's AI Chats
and Metadata sections, and the Article/Data transition.

**Redesigned 2026-11-30** from a Design canvas the owner worked through:
one reading column, with the day from midnight to midnight and the way to
the records under the story. Gone: the numbers strip (DayNumbers), the
Article | Data switch, the lane chart (DaylineChart) and the margin's
"Nothing recorded" marks. The weekly picture inside a section gave way to
a cover painted for each day (see "Figures").

## Why

The day article was written from the segmenter's event summaries: transcript →
5-minute summary → session content capped at 400 chars → a 1–3 sentence event
summary → the narrator. Four lossy hops, each told to be "factual", so each
removed what made the day matter. A day that mattered came out as a list of
apps, messages and errands.

The model judges what was significant; we do not compute a score for it. Our
work is choosing what input the model reads and the prompt it reads it with.

## What the spike established

- **The writer reads the day's data directly instead of summaries.** Full transcripts (silence dropped),
  messages grouped by thread, the owner's own words, the day's people as the
  wiki knows them, the owner's narrative identity as a lens, the pages for the
  days before, and an explicit list of hours with no recording.
- **Previous days' pages provide continuity.** Narrating oldest first, with the
  previous days' *new* pages as context, is what surfaced the day's significant event on
  a day whose audio never mentioned it. It is the change that improved quality the most.
- **Every sentence cites its evidence.** The writer tags each sentence
  (`[17:59]`, `[msg 19:40]`, `[gap]`); a light checker deletes sentences their
  evidence does not support. Tagging plus deletion made weak writers produce
  *short* pages rather than *wrong* ones.
- **Do not over-verify.** A strict checker plus repair plus "every conversation
  gets a clause" produced an accurate list of events instead of a readable page. We kept the
  light check and dropped the strict one.
- **Model.** Bake-off of 14 models, ZDR enforced: the Chat slot's
  `grok-4.7` writes the best pages for the price (~$0.06–0.15/day). Sonnet 5
  invented and ignored the discretion rule; Opus is best and ~3× the cost.
  Chat already defaults to grok-4.7, so the narrator needs no new slot.
- **Code computes facts; the writer does not state them.** "First time at X" was false in the
  spike (X had come up 7 times before); the weather station recorded no rain on
  a day the conversation talked about a storm. Anything stated as a fact about
  the day comes from code.

## The page

One page: the story in a reading column (38.75rem; 46rem at Full width)
centered in the page, with the margin to its right. Where the pane is too
narrow for both sides the column starts where the margin still fits, and
on a phone the margin drops under each block. The day's records are a
second view of the page, opened from the story's foot or from a sentence's
source; "← Back to the day" (or "to the sentence") returns, to the place and
the control you left. Toolbar: `Write a note · Edit · eye · ⋯`. Write a
note shows on a day that has begun; Edit shows when the day has a page and
opens it in the Pages editor.

The eye button beside the ⋯ menu is the veil, a per-device setting
(`stores/veil.svelte.ts`). It hides names, the writer's ⟦marked⟧ phrases,
every sentence, heading, list or quote about a sensitive matter
(`sensitiveSentence`: health, death and grief, money trouble, a fight or a
breakup, sex and intimacy, faith, drink and drugs, the law), your notes, and
the names and words in a card. While it is on, holding `V` lifts it.

The ⋯ menu holds the rest, in this order:

- **Rewrite this page…**, on a past day that has a page (see "Rewrite this
  page").
- **Paint this day**, on the same days while pictures are on (see
  "Figures").
- **History**; **Open in Timeline** (the one Timeline tab, moved to this
  day); **Copy link** (the day's URL; the row says "Link copied", or
  "Couldn't copy the link" where there is no clipboard).
- **Pictures**: Watercolor · Oil · Pencil · Gouache · Off, saved as
  `ui_preferences.day_pictures` (watercolor when unset).
- **Card**: Neutral · Warm · Dots · Lines · None, the paper the day's card
  is drawn on, saved as `ui_preferences.day_card` (neutral when unset). None
  draws no card: the picture and its label sit straight on the page. Under Dark the
  card is dark paper whatever the choice.

Focus starts on the menu's first row, ↑ and ↓ move, and Esc hands focus back
to ⋯. The rewrite's and the painting's status lines sit above the Abstract.

The story, top to bottom:

1. **Title**: the weekday and date, "Saturday, March 14", which opens the
   date picker. Under it a dateline: the year · the weather
   ("2026 · 73° / 51°", the day's high and low in °F from the weather
   records, left out when the day has none). There is no coverage line: the
   day line under the story shows what was recorded.
2. **Abstract**: one or two plain sentences: the day's one event and what
   made it that day. Body size. Its first letter is a two-line drop cap
   (`initial-letter: 2`, a float where unsupported) and the rest of its first
   word is EB Garamond SemiBold (`--font-serif-lead`), the one semibold on
   the page. An Abstract that opens on a link, a veiled phrase or emphasis
   keeps the cap and has no bold word.
3. Body: up to four sections, headings of 3–6 words naming a thing or a
   moment (never a bare proper noun), each with its span of time above it.
   Tables are allowed where the day has a list. A table, a map and a chart
   sit on the page's card (DayCard: a white sheet on a quiet ground); a quote
   is set at the prose's size on a quiet ground. Figures sit at the end of
   their section (see Figures). On a short page, one paragraph and no
   headings, the Abstract runs into that paragraph (`runInBlock`), so the
   day reads as one entry.
4. **The day, hour by hour** (DayHours): the chart kit's `dayline` drawn
   from the day's timeline events (`lib/wiki/dayHours.ts`): a stretch for
   each event, a thin line for travel, bare track where nothing was
   recorded. "Show it as a list" opens the same stretches as rows, with
   the unrecorded hours named. Under it, "See all N records from this
   day" and a count for each kind of record. A day with records and no
   events (a day still to come, with its calendar) has the link alone.
   With names hidden the chart and the list are blurred and inert.
5. Previous / next day as plain text: "← Saturday, October 3" and its
   Abstract, clamped to three lines; a neighbor with no page reads "No page
   yet".
6. **Similar days.**

A day with no page still shows your notes, says why it has no page, and
has its day line and records.

**The margin** sits beside the text column on a wide screen and drops under
its block on a narrow one. Code produces all of it; the writer produces none:

| | What it says | From |
|---|---|---|
| **Section times** (above the heading, not in the margin) | the section's span, quiet | the `[^cx-N]` footnotes code writes after the writer (`day_article::render`) |
| **Firsts** | a claret "new", then "The Ashgrove Museum / First visit in your record", "First visit in your record" alone for a place with no real name, or "First message from Nick"; beside the paragraph whose evidence spans the moment, one to a paragraph, three to a page, people and named places first | `/api/wiki/day/:date/firsts` (`wiki::day_firsts`), placed by `placeMarks` (`lib/wiki/dayArticle.ts`): a place whose earliest visit, or a person whose earliest message, falls on the day, once that kind of data has been collected for 14 days before it |
| **Your hand** | your notes | below |

**Your hand.** Handwriting on the page is only ever yours (the
`--font-hand` face): a note written from a card sits beside its sentence
with a pen bracket over that sentence; Write a note in the toolbar writes
about the whole day beside the Abstract. Notes are `wiki_notes` with an
`anchor` (`{quote, sentence}`, 0046) and keep the sentence's words, so they
find their place again after a rewrite, or sit beside the Abstract saying
what they were about. Nothing reads a day's notes yet; feeding them to the
writer is open.

**Evidence on click.** Click a sentence (or a table, a photo, a figure with
a source) and a card shows the source's own words: a message as sent, or the
recording's turns nearest the sentence, with the words the sentence shares
with them marked (`sharedRanges`, `lib/wiki/recordWords.ts`: content words,
stopwords dropped, a light stem). A sentence that shares no content word
with its sources says "This sentence shares no words with its source."
On a wide screen the card opens in the margin beside its sentence; with no
margin it is a popover, and on a phone a sheet. Its layout
matches the person card's: a kicker (kind · time · who; "Voices not identified"
on a recording), the body, one row of actions (Open the record · n of N ·
Write a note). ← and → step to the previous and next sentence or figure with
a source; Esc closes. It reads the writer's `[^ev-N]` tags; nothing shows
until asked.

**The person card** (DayGloss): a person's name opens it on hover, click or
Enter. "Person · as of Mar 14", the name, how you know them (the bond in your
own words, else the relationship on their record; left out when neither),
"Messages on N of the 31 days before" with a dot a day, then
Messages that month, First on record, Last before this day (which opens that
day), and Open <first name>. Computed as of that day by `wiki::person_gloss`
(`/api/wiki/person/:id/gloss`), for resolved people only.

Data: see Frontend. Arriving from a citation shows the cited record's words
at the top and puts "← Back to the sentence" in the toolbar, which returns to
the sentence that was clicked.

## Markdown

The article is one page, written in markdown by its writers. Where block
articles are on, it is a block page once opened ("Articles" in
[build/document.md](../build/document.md)): its sources, figures and veils
are the contract's own nodes, editable in the Pages editor, and its export
(`app_pages.content`, what every reader below reads) writes them back in
the shapes below.

- Marginalia are GFM footnotes rendered as sidenotes (the Tufte/Gwern
  convention); inline under the paragraph on a phone. Labels carry the kind:
  `[^ev-3]` evidence, `[^cx-1]` context.
- Evidence footnotes contain a ref to the record item (message id, transcription
  id), so the page can open it in Data.
- A figure is a fenced block of `key: value` lines that the page renders as
  DayFigure, at the end of the section that covers its time:

  ````md
  ```figure
  kind: quote
  text: Did you get home safe?
  who: Nick
  ref: data_communication_message:<id>
  time: 9:44 PM
  ```
  ````

  Kinds and their fields: `quote` (`text`, `who`, `ref`, `time`), `thread`
  (`refs`, comma-separated `table:id`), `route` (none), `picture` (`src`,
  `caption`, `style`, `time`).

## Pipeline (`narrate_day`, v2)

1. **Assemble** (code): cleaned transcripts grouped into conversations;
   messages by thread with reactions folded and lurked-in group threads
   collapsed to a count; the owner's own words; the day's AI chats and page
   edits; the day's people with name, aliases and their wiki page excerpt;
   narrative identity; the previous three day pages; gaps (coverage, missing
   streams).
2. **Scout** (Lite slot): reads all of it and chooses the day's shape, its
   lede and the moments worth keeping; code attaches those passages word for
   word. **Write** (Chat slot, reasoning low): tagged sentences, `Abstract:`
   first, and at most one figure line at the end.
3. **Check** (Lite slot): each sentence against the evidence it cites plus the
   rest of that conversation; unsupported sentences are deleted. No repair
   pass. The Abstract is checked loosely against the body and never rewritten.
4. **Names** (code): every person's name resolves to a person record or
   appears in the day's data; otherwise its sentence is deleted.
5. **Figures** (code): the writer's quote or exchange is kept only when the
   source data supports it, and the day's route is added when the day travelled
   (see Figures).
6. **Render** (code): tags → evidence footnotes; section time spans →
   context footnotes. The margin's gaps and firsts are not in the markdown:
   the page computes them when it draws (see "The page").
7. **Save**: `save_day_article` writes through the pool, so it writes only a
   page nobody has written in and nobody has opened: it keeps a page whose
   upkeep is off, one with a human edit, and one with a CRDT (opened in the
   editor, however long ago), and says which (`SaveOutcome`). Narration
   checks the same guards before the writer runs, so a refusal costs no model
   call, and writes a day once (`NarrateOutcome`). A page it writes lands in
   one transaction with its edition (`machine_text`) and the day's
   `narrated_at`, so a failure leaves no written page for the queue to pay
   for again.

Order: the catch-up queue narrates **oldest first**, so continuity flows
forward on the first pass. The intended follow-on, a day re-narrating when the
day before it is rewritten, is **not built**: a rewritten day's next three
pages keep what they read of the old one. A backfill of the last three weeks
runs once, oldest first, then the novelty index re-embeds all of it together
(the embedding detects the writer's style; a mixed corpus would mark every
new day as novel).

## Rewrite this page

Built on `wave` 2026-10-07: the server endpoint and the day page's action, the
first row of the ⋯ menu on a past day that has a page (`DayPage.svelte`,
`lib/wiki/dayRewrite.ts`). The row reads "Writing this page…" and Edit is
disabled while the rewrite runs; a line above the Abstract shows the result.
It lets the owner regenerate a past day's page from the same data with the
same writer (`day_summary::rewrite_day_page`), when the page is wrong or the
writer has improved.

- **One writer per day.** Narration and the rewrite both take a session
  advisory lock on the date, on a connection detached from the pool
  (`try_lock_day`). The lock prevents paying for the same day twice; it does
  not protect pages. The guards above and the CRDT's staleness check do that.
- **The request returns immediately.** `POST /api/wiki/day/:date/rewrite` refuses
  what needs no model call (`not_over` 422, `no_page` 404,
  `pending_suggestion` 409 while a block page has a suggestion the owner
  has not accepted or rejected, which a new draft would overwrite, `needs_consent` 409, `rewrite_in_progress` 409 while a rewrite of
  the day runs, `busy` 409 while another writer such as narration holds
  it), takes the lock, and hands
  it to a task; `GET` on the same path reads how it went from an in-memory
  board (`DayRewrites`). A restart forgets the board, and an interrupted
  rewrite is not resumed, because resuming would pay again.
- **Only the writer has a time limit.** Its model calls get 20 minutes
  (`REWRITE_TIME_LIMIT`). Once a draft exists the write runs to the end,
  because one stopped partway could leave the page changed in open editors
  but not saved, versioned or recorded.
- **Consent.** A page that may contain the owner's words (a human edit or a
  version put back, upkeep off, text that is no longer what the server last
  wrote, or, on a page from before narration recorded its edition, any
  version at all) is rewritten only when they agree to replace them.
- **Through the CRDT, undoable.** The draft must have an Abstract and a
  section. The page is read again, kept as a restore point (fail closed), and
  replaced by line through the server's own `YjsState`, so open editors
  receive it; any change since the rewrite began refuses it. The rewrite's
  version is credited to the server, and History shows one entry whose undo
  puts the old page back.
- **Bookkeeping**, in one transaction: the edition (`machine_text`), the
  owner's edit stamp cleared unless an edit landed after the write, and
  `narrated_at` restamped, which, with the wiki editor on, schedules one
  revision each for the year and chapter at their next interval. Upkeep is not
  changed. A draft that is on the page but not saved yet counts as a
  completed rewrite: it is versioned and recorded, and the save queue saves it.
- Notes are untouched; a note whose sentence was removed sits beside the Abstract.

## Figures

Figures show what prose cannot. By default a page has none. A page carries at most
the one figure its writer chose, the route when the day travelled, and now
and then a picture.

### Built

- **A quote or an exchange**, the writer's one choice
  (`day_article::take_figure`, `verify_figure`). The writer may end its
  output with one figure line, taken from a light moment (something funny,
  warm or plainly the owner's), the owner's own words first, never from a
  hard conversation: `Quote: "<the words, exactly>" [17:59]`, under 25
  words, or `Exchange: [msg 21:44] [msg 21:45]`, two to four messages in a
  row from one thread. The line never stays in the prose. Code keeps a quote
  only when its words appear verbatim in a passage it cites (veil marks
  dropped, curly quotes straightened, spaces collapsed; 3 to 35 words), and
  an exchange only when its messages are consecutive in one thread;
  otherwise there is no figure. A quote's `who` is "You" for the owner's
  message, the sender's name when the wiki knows them, "In a message" when
  it doesn't, and "In a recording" for audio, because the recordings never
  say which voice is the owner's. The page sets a `quote` large with who and
  the 12-hour time under it, and a `thread` as dialogue; either opens its
  records in the evidence card. The prompt's rule for hard conversations
  still says to paraphrase other people there and never to take the figure
  from one.
- **The route**, placed by code (`day_article::route_moment`): when the
  day's GPS fixes (accuracy 100 m or better, spikes dropped) moved 20 km in
  all or lie 200 km apart, a `route` figure closes the section that holds
  the middle of the day's longest movement. The page draws it from the day's
  timeline (`lib/wiki/dayRoute.ts`): a map of the day's city with its stops
  and, when the fixes lie 200 km apart, a second map of the long move from
  the phone's own fixes, dashed into any fix that came more than ten minutes
  after the one before. Caption: "Where your phone was. Dashed where it went
  quiet." Nothing draws without location data.
- **The card** (`api/day_picture.rs`, `DayPictureCard.svelte`): one subject
  painted for each finished day, cut out of its white and set on a small
  card of paper the app draws. The card floats beside the title and the
  Abstract, tilted a little; where the pane is narrow it sits centered above
  the title. Its label is the caption's two lines and the date, in a
  typewriter face, with a small ∴ in the corner.
  - The ∴ opens the card's menu. "Paint it as" lists up to three other
    subjects from the day (`GET /api/wiki/day/:date/picture/subjects`: one
    director call asked for five picks, each checked as the daily pick is,
    none the card's current subject); a field takes a subject you type; and
    Paint it again lets the director choose afresh. A chosen subject goes
    back as `pick` and is checked again; a typed one goes as `ask`, the
    director writes its scene and label, and it is refused before any call
    when it names a person (`not_paintable`).
  - A person is any name the record has for the day, any name the page
    links as a person, and any veiled name the page uses as one ("you and
    ⟦Mara⟧", "with ⟦Mara⟧", "⟦Mara⟧ said", "⟦Mara⟧'s"). None of them is
    offered as a place or sent to the painter.
  - Only what an image model can draw truthfully, the first of these the
    page gives: a thing the day turned on, painted as a still life (the dish
    they cooked, the game they played), a well-known public place the page
    names (a church, an airport, a stadium, a museum), a setting of travel the
    page's words put the day in (an airport gate, the view from a plane
    window, a train platform), the city the day was in, another setting (a beach,
    a park, a rainy street, a lakeshore, a hiking trail), and last the sky
    that day, which every day has. Never a particular person: people only as
    a few small figures seen from behind or far away, with no faces. Never a
    home, a medical place, a workplace, or anything from a hard or private
    conversation.
  - Code finds the candidates: the places the page veils that read as
    names, each marked when it is the day's first visit in the record; the
    settings its words cue; and the sky. A director on the Lite slot reads
    the page, footnotes stripped, the candidates and the captions of the last
    two weeks' covers, and picks a candidate by its number, or names a thing
    in the page's own words, with a scene for the painter and a caption of
    two short lowercase lines joined by " / " ("plum cake / a
    sunday bake"). Code checks the pick: the candidate is on the list, or the
    thing stands on the page in a sentence that veils no hard matter; the
    subject is no person and no home or medical place; neither scene nor
    caption names a person from the page or a veiled phrase other than the
    subject; both name the subject; and it is not yesterday's subject again
    (the sky may repeat). A failed check is asked once more, told why.
  - The Image slot paints it (about $0.067) in the owner's style:
    watercolor by default (an ink and watercolor sketch: a sepia pen line
    and clear washes that fade into the white), oil, pencil or gouache, or
    no pictures at all (the ⋯ menu's Pictures choice). Watercolor and pencil
    sit in the card's paper with no shadow; the solid styles stand on it with
    a soft one. Every prompt carries the guardrails: no text,
    no logos, no signature, no frame, no faces, and the subject alone on pure
    white. The server cuts the subject out of the white (`cut_out`) and
    stores a cropped PNG in the media store, set in as a `picture` figure
    with `ground: clear` after the Abstract, before the first section. A
    painting that did not keep to white is stored whole as a JPEG without
    `ground`, and the card fades its edges into the paper. A picture figure
    there is the page's card: the day page lifts it out of the story and
    draws it beside the title, its label veiling the place as the page does,
    and the days on either side show theirs as small cards. A rewrite keeps it (`carry_pictures`).
  - A picture figure inside a section is an older page's, from when one was
    painted a week. It is still drawn where it sits; nothing paints one now.
  - It is saved the same way as a rewrite: under the day's lock, through
    the editor's document, after a restore point, as a version credited to
    the server ("Added a picture" in History). The edition (`machine_text`)
    takes the picture only when the page equals it, so a picture never makes
    a page look edited by its owner.
  - **Paint this day** in the ⋯ menu asks for one now
    (`POST /api/wiki/day/:date/picture`, optional `{style}`, about twenty
    seconds), and paints over a cover the page already has. It answers
    `{painted: true}`, and the page reloads its text, or a reason
    (`nothing_to_paint`, `busy`, `billing`, `failed`) the page says in a line
    above the Abstract. Otherwise a daily tick in the core
    (`day_picture::spawn`, off in a dev checkout unless
    `VIRTUES_DAY_PICTURES=1`) paints, when pictures are on, the finished days
    of the last three that have a page and no cover, newest first, skipping
    pages whose upkeep is off. A failure stops the tick.

### Open

- **Photo**: only with words attached (sent with a caption, replied to,
  talked about). Needs the Mac collector to upload message image attachments
  (images only, ≤10 MB, resized on the box; not-yet-downloaded files
  recorded and retried; deleting the message removes the image). iOS cannot
  read iMessage.
- Later, a cheap scout with `sql_query` (≤5 queries, query saved with the
  figure) may propose a comparison against the owner's own baseline. It must never
  make a causal claim.
- A replay of the day's moment, as a still or a clip (tabled, below).

Collections (questions asked, songs, purchases) are **tables in the prose**,
written by the writer, not figures.

Tried and rejected on the page: a coverage chart as the figure, a sky
ribbon, a month of dots (there was data every day, so it showed nothing). Rejected
2026-10-07 in the redesign's mockup: a painting as the page's header, and
a symbolic ink tailpiece (an object from the day, drawn at the page's end).

### Tabled: a replay of the day's moment

The idea is good but the execution is not ready, so it is on hold. It is a
small illustrated replay of one notable moment (a kite that would not fly, a
cake that collapsed, a wrong turn on purpose), anchored to the recording
or message it came from, with the source quoted beside it. Data charts become
the exception, roughly weekly, when a real pattern turns up.

What four spikes (2026-09-29) established:

- **Data figures as HTML are cheap and reliable, but look like data-science charts.**
  Lite (`gpt-6-luna`) wrote five working figures at ~$0.002 each against Chat's
  ~$0.058, when the host sets `window.DATA` from read-only queries and the model
  writes only the view. Both models turned "a route" into distance-over-time
  unless the brief named the form.
- **Having the model write a scene script for an engine works better than
  having it draw.** Lite reads the source lines and writes a scene script (stage, light, cast, props, two to five beats) in a fixed vocabulary for
  ~$0.0003; an engine acts it out. Scripts were thin (props missing from the
  scene) and once stated a joke as fact in the caption, so captions
  need the sentence check.
- **Pixel art and vector puppetry do not fit the product's look.** Tried: 8-bit sprites in two
  palettes, then shadow theater, Greek black-figure frieze, manuscript
  marginalia, an annotated scientific plate with chronophotographic ghosts, and
  a single self-drawing line.
- **Painted stills came closest.** The Image slot model made usable watercolor,
  oil, charcoal and notebook-pen pictures of each moment at $0.067 and ~12 s,
  first try; the page can animate them at no cost (bloom, push, draw-on).
  They invent the surroundings (city, dog breed, clothes), so a real reference
  photo of recurring people and pets is the next step there. The weekly
  picture uses painted stills for places only (above); a moment with its
  people or pets stays here.
- **Video: only Veo meets the zero-data-retention requirement.** Seedance and Kling have no ZDR
  provider on the gateway and were refused. Veo 3.1 Lite: 4 s at 720p, $0.12,
  ~40 s, and it kept the painting's medium; it refused one scene on moderation
  grounds without giving a reason.

Open before resuming: a visual style that is clearly Virtues' own (none of the
above was), a cast that stays recognizable across days, and whether a replay is daily
or only when the day has a picturable moment.

## Frontend

Built (see "The page"): DayArticleBody, drawing paragraphs sentence by
sentence (DayInline) beside its margin; DayCard; DayHours; RecordCard;
DayGloss; DayHand; DayFigure. The records view, top to bottom:

1. **Cited in the article**, when a citation opened the records: the cited
   record's time, kind, label and words.
2. **Places** (`DayPlaces`), when the day has location: the stops on a strip
   across the day's clock and the track and stops on a map; hovering the
   strip moves a dot along the track. A stop nobody named reads "Unnamed
   place".
3. **Event timeline** (`EventTimeline`): the segmenter's events, collapsed,
   with the one most unlike your usual open and badged "Most unlike your
   usual". Each lists its people only, never the owner, and its place only
   when the place has a real name; an unknown stretch reads "Not recorded".
   The event labels show here and on the story's day line; they are the
   weakest data on the page.
4. **Data ontologies**: every record of the day in one chronological grid,
   with a chip per ontology to filter it.

The timeline's words come from the segmenter (`SEGMENT_PROMPT`,
`day_summary.rs`). Its dossier opens with a `<you>` block naming the owner,
so the owner is "you" and never a companion. A label is 2–6 specific words
that use the day's people and what came before, naming a person only where
the data places them (on the thread, on the call, in a corroborated calendar
entry). A summary is one or two plain sentences on what mattered: who, what
was said or done, and where only when the place has a real name; never
distances, speeds, coordinates, message counts, silence or ambient noise.
Days segmented before that prompt keep their old words until they are
segmented again:
`virtues day-summary --segment-only --from YYYY-MM-DD --to YYYY-MM-DD`
re-segments a range oldest first, one Chat-slot call a day, then rescores what
it segmented, since each day's novelty is measured against the days before it.

Open on the page:

- Re-segmenting the box's backlog with that command.
- Naming places. A stop nobody named reads "Unnamed place", and nothing
  names a city yet, so the dateline carries no place. A place-naming agent
  is open.
- Numbers on the page. The strip of pinned measures was removed on
  2026-11-30 until the measures are right (the server's
  `/api/wiki/day/:date/measures` route is still there). Custom measures
  described in a sentence, and practices with a check-in, were in an
  earlier mockup.
- A clip or video of the day's moment (see Figures).

## Slices

1. Backend: assembly, prompt, check, names, marginalia, oldest-first queue.
   Behind the existing narration path; re-run on dev against a box copy.
2. Frontend: the page above: the story and its records, the margin, the
   cards, figures.
3. Backfill three weeks on the box, re-embed.
4. Mac attachments upload; photo figure.
5. Veil, Similar days; the chaos/order mark is not built.

Delete this plan when slice 5 ships; what survives is a record and a manual page.
