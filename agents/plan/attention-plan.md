# Attention and Time References

**Status:** Open. What is left is surfacing coverage, composing the novelty
input, deterministic anticipation refs, and revision on new refs. See "Next".

Goal: the life wiki works out which parts of a day mattered by counting how
often other data refers to them, without guessing how anyone felt.

## The problem

An invented example: Nick arranges by message to meet David Okafor and sign a
lease, pays where they meet, and messages about it that evening. Three things
can go wrong.

1. **The occasion is cut into unnamed pieces.** Fixed for the timeline:
   messages reach the segmenter placed in time and carrying their text, one
   `[messages]` line per run of a conversation. Without both, no prompt
   wording can name the occasion (a test in `api/day_summary.rs` pins this).
2. **A routine stretch gets the novelty badge.** See "The novelty vector uses
   the wrong input".
3. **The aftermath is invisible.** Every record stores one time, when it was
   recorded. Only `data_calendar_event.start_time` stores a time the record
   is about. A message at 18:00 about something at 09:30 is filed as an 18:00
   event, so nothing counts as a reference back.

Segmentation reads only the evidence inside an event's own window. Naming a
planned occasion needs the arrangement before and the reaction after, which
only a ref across time supplies.

## Attention: four phases and when each is available

Importance is how often other data refers to a thing. Counting references is
observation, and naming a feeling is inference.

| Phase | What it counts | Known when | What it may change |
|---|---|---|---|
| anticipation | references before | at cut time | the boundary, the label, the summary |
| convergence | sources agreeing during | at cut time | confidence, event class |
| aftermath | references within days after | days later | rank, a rewrite |
| persistence | references weeks after | weeks later | long-term weight |

Anticipation is the only phase known before the cut, so only it can fix a
boundary or a name. The others can re-rank or trigger a rewrite, and nothing
revises a day for them yet.

Convergence exists as `wiki_events.confidence` (`dayline/annotate.rs`): how
many distinct record types have rows inside the event's window (3 or more is
high, 2 medium, else low). It counts sources and does not say the label is
right. The event API does not return it and the web app does not show it.
Show it under the word coverage.

## What may be asserted, linked, and noted

| Act | Writes | Bar | Who may |
|---|---|---|---|
| link (a ref) | `wiki_refs` | a rule, or a human | never the writer of prose |
| note (a proposal) | `wiki_notes` | must cite; at most 3 a run | a pass with a whole session in context |
| assert (prose) | `event_summary`, the article | evidence in the window | the detective and the narrator |

### Linking

- **A model may not write a ref.** Semantic entity resolution was deleted
  for this failure class: it produced a negligible share of refs, each only
  through an alias a human wrote, and left mentions that never resolved and
  a review queue nobody cleared (`entity_resolution/mod.rs`).
- **Two paths write a ref.** A rule (an explicit date or time in the text, a
  conversation that continues across the event, a calendar title match, a
  merchant match), or a note citing both records that a human or the article
  editor promotes.
- **`wiki_refs.entity_type` allows `person`, `place` and `organization`.**
  Migration 0026 removed `thing`, `event`, `day` and `thread`, which nothing
  wrote or read. Step 4 adds the types it writes in the same change as their
  writer and reader.
- **Anchor attention on the conversation.** A first meeting is with someone
  new, so a measure built on resolved people scores it at zero. Measure how
  far a conversation departs from its own baseline: a new one has none, and
  a family group chat is quiet on an ordinary day.

### Noting

`wiki_notes` is the one place a claim waits before it is accepted. The rules
are in the schema and the code:

- A machine note cites its evidence (`wiki_notes_machine_must_cite`) and
  decides nothing. Notes are the writer's only output; it never touches the
  graph.
- A note leaves pending as `accepted`, `dismissed` or `absorbed`, and never
  expires.
- `write_machine_notes` has no caller outside tests
  ([wiki-notes-plan.md](wiki-notes-plan.md) plans the writer).
- **Attention counts are not notes.** A count of references comes from a
  sweep over rows, nobody can accept it, and `wiki_notes` has no unique
  constraint, so a job would insert it again on every run. An automated note
  writer needs that constraint first.

### Asserting

`SEGMENT_PROMPT` carries `MESSAGES ARE PLANS TOO` and `DO NOT QUOTE PEOPLE`.
If an event is ever named by quoting evidence, the quoted text must be the
owner's own: messages they sent, titles on a calendar they own, their notes.
Never `data_audio_session.content`, which is model prose over ambient audio
that includes podcasts, television and strangers.

## The novelty vector uses the wrong input

Search embeds an event's label, `event_summary` and `user_notes`. Novelty
embeds `summary.trim()` alone (`embed_input_for_event`,
`dayline/embedding_ops.rs`), and it feeds the day line and the "Most unlike
your usual" badge. That vector describes prose the model wrote, so the same
morning in 12 words and in 60 scores differently.

- **Geometry: fixed.** `local_novelty_z` is a Local Outlier Factor with no
  centroid. `usualScore` (`lib/wiki/dayLine.ts`) reads it first, then
  `novelty_z`.
- **Input: open.** Build the vector from the event's evidence: label,
  subjects, source record types, merchants, places, the dossier slice.

The rule: an embedding used for retrieval may come from prose, and one that
scores something about a person's life must come from evidence.

## Revision

The trigger is fingerprint drift, and no counter of new refs is kept.
`wiki_days.sources_fingerprint` gates re-segmentation and today only skips
work. The `dirty_at` columns, `segmented_at` and `refresh_after_new_refs`
were dropped (migrations 0011 and 0024).

Re-segmenting destroys things (new content-addressed ids, stranded search
chunks, discarded scores) and re-narrating does not, so two fingerprints are
needed:

| Fingerprint | Covers | Gates |
|---|---|---|
| `sources_fingerprint` | the day's own rows | re-segmentation. Leave as is. |
| `refs_fingerprint` (not built) | plus inbound refs | re-narration only |

A Saturday message about Thursday must be able to cause Thursday's rewrite
without causing Thursday's re-cut.

Before a revision queue is switched on: the hourly `day-summary-eod` skill
needs a narrate-only path (`--narrate-only` is only a CLI flag); the loop
has to converge, since a pass that re-dirties days could cause up to 24
narrations a day against 1 today; and a worth gate needs a writer.

## Rejected

- **Attention anchored on `entity_id`.** It grows with contact frequency and
  scores a first meeting at zero.
- **Hashing the dossier text as `sources_fingerprint`.** A neighboring day's
  data would trigger a destructive re-cut.
- **Deleting `local_novelty_z` or the badge.** The page reads the first, and
  surprise is a useful signal; the word and the input were wrong.
- **Renaming `entity_id` and `entity_type` to `subject_*`.** The name serves
  three unrelated things across many files, and the ref picker breaks.

## Next

In dependency order:

1. **Show `wiki_events.confidence` as coverage.** Add it to the event
   selects and draw it on the event timeline. Display only.
2. **Compose the novelty input from evidence**, then re-embed every event.
3. **Hide one event.** No route sets `user_hidden` or the label fields on a
   single event. Add one before any "hide" in the UI.
4. **Deterministic anticipation.** Write refs where the link is literal (an
   explicit date or time in text the owner sent, a conversation continuing
   across the event, a calendar title match) and feed them to the dossier
   as intention lines under the calendar rules.
5. **`refs_fingerprint` and narrate-only in the skill**, with a worth gate
   and a ceiling on calls per horizon. Only after step 4 produces refs.

Done since this list was written: the badge reads "Most unlike your usual"
from `local_novelty_z`, and the catch-up queue skips a day without enough
evidence and parks a failing day after eight attempts (`next_catchup_day`).

Undecided:

- Whether a model may answer a closed question for a time reference ("does
  this message refer to one of these 12 events, or none?"). A closed set
  cannot leave an unresolved mention, yet it is close to what was deleted.
- Whether the activation gate changes. It refuses a day with no source that
  has a span, so a day of only messages gets no events. Loosening it risks
  invented boundaries.

## Related

[day-article-plan.md](day-article-plan.md),
[the-day.md](../build/the-day.md),
[event-timeline.md](../build/event-timeline.md),
[wiki-maintainer.md](../build/wiki-maintainer.md) (the note rules),
[article-resolution.md](../record/article-resolution.md) and
[privacy-boundary.md](../build/privacy-boundary.md) (message bodies reach
the Chat slot).
