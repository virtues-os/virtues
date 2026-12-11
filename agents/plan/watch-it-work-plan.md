# Watch it work: how a chat answer was found

**Status: slices 1 and 1b are built.** Nothing else here is built.

Four features for one assistant turn in chat: the citation card (slices 1 and
1b), the search shown live in the status label (slices 3 and 4), the search
inspector (slice 5), and a replay of how the answer was found (slice 6). Slice
2 makes the status label say what was sent to the model.

The designs are on the "Sources paradigms" design canvas: "1, round 4. The
popover, polished"; "6e" and "6f" in the round 6 chat row; "6a, in the app.
The ranking you can move"; and "Tech prosumer, round 4. Watch it work". Where
the canvas and the code disagree, the code wins.

## The rule for the replay

**Every beat in the replay shows something this turn recorded.** If the turn
did not record a fact, the beat that would show it is skipped. The replay
never fills a gap with an animation that only looks like evidence.

The canvas breaks this rule once: it shows a reranker reordering the top two
results. The engine has no reranker (`search/query.rs` says why), so the
replay has no rerank beat.

## What is built

**Slice 1, the citation card,** and **slice 1b, one RecordCard wherever data
is cited.** A link to a record opens the same card in a chat answer, in a page
and on a day page.

- `components/RecordCard.svelte` is the shell: beside a day page's sentence, a
  popover under the link, or a sheet on a phone. ← and → step and stop at the
  first and last source. It draws query and web citations itself.
- `components/RecordCardBody.svelte` draws one source by kind and marks the
  words the citing sentence shares with the record.
- `utils/recordCards.svelte.ts` keeps the open card for a chat answer or a
  page. `parseRecordRef` and `isRecordRoute` are in `utils/refRoutes.ts`.
- `Ref` draws any link to a record as a citation (`ref-link--cite`) and sends
  a `recordcite` event up. Records have no hover preview.
- The open action is the surface's: "Open beside", "Open the record" on a day
  page, "Show all rows" for a query.

Not done:

- A recording's body has no play button or waveform.
- The footer has no found-by line. That needs slice 3.
- In the page editor a keyboard user cannot reach a mention's card
  (decision 6).
- It was checked on invented records and has not been seen on a real chat
  turn.

## Facts the remaining slices depend on

Read from the code on 2026-12-01.

- **A tool call's whole output is stored with the message,** so a turn opened
  next week still has it.
- **`semantic_search` returns no score**, by design. The wiki has no tool of
  its own: it comes back as `from_your_wiki`. `sql_query`'s output gets a
  top-level `ref: /chat/<chat>/tool/<call>`. `web_search`'s query goes out
  through the Lite model.
- **The engine computes and drops** α, the size of each arm and of their
  union, which arm found each result, and each passage's standardized meaning
  and word scores (`dz`, `bz`). Every passage in the union gets a meaning
  score, including those only the word search found. The blend is
  `(1 − α)·dz + α·bz`, plus 1.0 for a project's members in a project chat, and
  only then does each record keep its best passage.
- **The model sees** the tool output with each `ref` shortened to a handle and
  clipped at 96 KiB (`to_llm_content_cited`). Nothing records which handles
  the answer cited; the client reads the links from the answer.
- **The server sends `model` with each message and the client drops it.**
  `app_ai_calls` records the route (`wallet` or `byo`); the message row does
  not.
- **Zero data retention is enforced in virtues-api per catalog model.** A BYO
  route skips virtues-api, so nothing is enforced for it, and the server keeps
  no per-call record of whether retention applied.
- **The chat title** is a separate Lite call, sent the first 200 characters of
  each of the first six messages.
- **Tool finish times are not recorded**, and the calls in one step run in
  parallel. The replay is paced for reading and does not need them.
- `n_docs` counts passages. The record count `/api/search/status` runs is too
  slow to run per turn.

## Slice 2: the status label says what left

- Keep `model` on `MessageMeta` (`convertMessageToParts` in
  `chat/state/transcript.ts`).
- Record the route on the assistant message: a `route` column on
  `app_chat_messages`, written in `persist_turn` from the value the
  `app_ai_calls` row gets. Claim the number first with
  `make migration NAME=chat_message_route`.
- When a turn used record tools, the done header reads "Worked for 14s ·
  Searched your records 2 times, sent 9 records to <model>". The count is the
  number of distinct `ref`s across the turn's successful tool outputs. Other
  turns keep today's tool nouns.
- The open block adds one line about what left:
  - **Wallet route, catalog `zdr` is `all`:** "Sent under zero data
    retention."
  - **BYO route:** "Sent to your own endpoint at <host>." No retention claim.
  - **Anything else:** no retention claim.
  - **Clipped:** when a tool output was over the clip, say how many rows the
    model saw.
- The title call gets one line: "The Lite model wrote this chat's title from
  its first lines."

**Done when:** the label for a BYO turn makes no retention claim, and a test
covers each route case.

## Slice 3: a search trace

- `recall_and_fuse` returns, for each phrasing: the size of each arm and of
  their union, α, and for each result which arm found it (`meaning`, `words`
  or `both`).
- The inspector also needs each passage's scores, stored as compact arrays:
  - `trace.records: [[record_type, record_id], ...]`, each record once per call.
  - `trace.phrasings[i].candidates: [[record_index, dz, bz, boost], ...]`,
    scores rounded to 3 decimals and `boost` 0 or 1.
  - At most 400 passages per phrasing: about 8 KiB each, 32 KiB for four.
- With these the client reruns the ranking for any α: blend each passage's
  scores (adding 1.0 where the boost applied), keep each record's best
  passage, cut to `recall_limit`, merge by rank when there is more than one
  phrasing (k = 60, a pool of 30), cut to the limit. The trace stores
  `recall_limit` and the limit. Keep the client's version next to a Rust test
  that checks both give the same order for one fixture.
- `search_multi` returns this as a `SearchTrace` beside the results, with
  `n_docs`. `semantic_search` writes it into its output under `trace`.
- `to_llm_content_cited` removes `trace` before the model sees the output.
  Test that the model's view never contains it. Compaction clips replayed
  results to 2 KiB; check that the trace cannot take that budget ahead of the
  results.

**Done when:** a stored `semantic_search` output carries a trace, the client's
rerun at the turn's own α returns the turn's own results in order, and the
model's input is byte-identical to what it was before.

## Slice 4: the search, live in the status label

Two designs are on the canvas (decision 5):

- **6e, a strip** about 48px tall under the label, with a meaning row and a
  words row. They fill one tick per passage, slide into one combined row, and
  the top results rise as navy dots. It folds away when the answer starts.
- **6f, a mark:** a 96px plot beside the label, meaning across and words up.
  Dots come in from the two edges and the cutoff line draws in at the turn's
  α. When the answer starts the plot shrinks to a 16px mark at the front of
  the label, which stays and opens the inspector.

Both play in the same order, each step reading a value the turn has:

1. **`tool-input-available`:** "Searching your records for <query>". The strip
   or plot appears empty.
2. **`tool-output-available` with a trace:** the arms fill, merge, and the
   results are picked out. Counts come from the trace ("200 by meaning · 200
   by words", "341 combined", "words count 20%", "10 kept").
3. **Sending:** "Found 10. Sending them to <model>", with the claret dot.
4. **The first text delta:** the strip folds or the plot shrinks, and the
   label becomes slice 2's done label.

Rules:

- **It never delays the answer.** It runs on the client after the output
  arrives. If text starts first, it jumps to its last frame within
  `--motion-state`.
- **Several phrasings:** one tick or dot per record, and the merged list. The
  plot cannot show several phrasings on one pair of axes, so the mark then has
  no cutoff line. **Several search calls:** each plays in turn.
- **No trace** (older turns, `sql_query`, `web_search`): today's label.
- **Reduced motion:** the final state with its counts.
- At most about 120 ticks or dots, in plain DOM. Travel times (600 to 700 ms)
  are content timings, declared in the component on `--ease-premium`. The
  strip or plot is `aria-hidden`, since the label already says the words.
- It lives in the header of `ThinkingBlock`, fed the `semantic_search` part.

**Done when:** a real turn plays it between the search finishing and the first
word of the answer, a turn whose answer starts at once skips to the end, and
an older turn shows today's label.

## Slice 5: the search inspector

In the opened status block, under the `semantic_search` line:

- **A plot** of every record in the union at its best passage for the current
  α: meaning across (`dz`), words up (`bz`). Records sent to the model are
  navy, and a dashed line marks the cutoff.
- **The list** of what was sent, with "meaning", "words" or "both" on each row.
- **A control, "Words count for":** 0 to 100%, with marks at the turn's own α
  and at the 40% cap. Moving it reruns the ranking from the trace, reorders
  the list and turns the cutoff line. A line under it names what would come in
  or drop out and says the answer used the turn's own list. "Back to this
  search" resets it. Nothing it does changes the answer or the next search.
- **Several phrasings:** one plot per phrasing with a switcher, and the merged
  list.
- **Pointing at a dot or a row** highlights both and shows the title and the
  two scores.

The canvas draft puts word-only matches in a column at the far left, as if
they had no meaning score. They spread across the plot. The passages the word
search did not find share one word score and sit on one line along the bottom.

**Done when:** at the turn's own α the plot and list match what was sent,
moving the control gives the same order as the Rust ranking, and keyboard
users can reach the control and every row.

## Slice 6: Watch it work

"Watch it work" in the open status block opens a tab beside the chat at
`/chat/<id>/watch/<message>`. It plays once on open and has Replay.

| Beat | Shows | Comes from |
|---|---|---|
| 1. What could be searched | The count, and a field of dots spread by time and kind | `trace.n_docs`, plus a new cached per-kind monthly histogram (`GET /api/search/shape`). The field shows how the index is spread; it is not one dot per record |
| 2. The question | Each phrasing, the two arms, how much words counted | Tool `input`; `trace` |
| 3. What came back | The results, placed by date and ordered by rank, each marked meaning, words or both | `results[]`; `trace` |
| 4. What left | A claret "Leaves your server" line, the count sent, the model, and slice 2's retention line | Tool outputs; `model` and `route` |
| 5. What the answer used | Small record cards with a line to each sentence that cites them, and a short note under each | Links in the answer; `trace` |
| 6. Back to the answer | The answer as it reads in chat | Message text |

- **`sql_query`** shows at beat 3 as "Counted on your server: 61 rows", and at
  beat 4 says whether the model got the rows or a clipped part.
  **`from_your_wiki`** shows as "Read your wiki" with the subject names.
  **`web_search`** shows at beat 4 as "Your search words went to the web
  search provider."
- **Older turns** have no trace: beat 2 shows only the phrasing and beat 3 has
  no meaning or words marks.
- **Reduced motion:** each beat is a still frame with Next and Back.
- Travel times of 600 to 900 ms are longer than the shell scale allows. The
  replay is content, so it declares its own timings. The dot field goes on a
  canvas: several hundred dots are too many DOM nodes to animate.
- The index size says "passages" until the indexer keeps a record count
  (decision 4).

**Done when:** a real turn replays with each beat drawn from its stored data,
a turn from before slice 3 plays its shorter version, and reduced motion shows
the same facts as still frames.

## Later

Record a clip with `MediaRecorder` on the replay's canvas, so nothing leaves
to render it (the owner number on the clip, "Server No. 0412" on the canvas,
is an undecided product question). Matched words for each result, which needs
BM25 to return the query terms that hit. A second source agreeing in a card,
from a `location_visit` lookup. Per-tool start and finish times. Watch it work
on the day page, the wiki editor, transcription and search: the canvas has
round 5 drafts, and each needs its own trace.

## Decisions for the owner

1. Should people, places, organizations and days also open a card on a click,
   in place of the hover preview? Recommendation: not yet. They have pages of
   their own.
2. Should they take the navy dotted look that links to data have, or keep
   `.ref-link`?
3. Should the replay open in a tab beside the chat, or in place over the turn?
4. Should the index size say "passages" now, or wait for a record count?
5. For the live search, 6e (the strip that folds away) or 6f (the plot that
   shrinks into a mark)? The mark stays as the way into the inspector. The
   strip is easier to read while it plays.
6. Should Enter open the card for a selected mention in a page, so a keyboard
   user has a way in?
7. `CLAUDE.md` now says not to mark work as on or off your server anywhere a
   person looks. Slice 2's "what left" line and beat 4's "Leaves your server"
   were designed before that rule. Do they stay, change or go?
