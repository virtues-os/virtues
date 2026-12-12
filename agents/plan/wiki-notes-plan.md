# Wiki notes and merge

**Status:** Gated on the prerequisite below. Only the people merge is built.

**What is left of the wiki consolidation.** The rest shipped and is recorded in
[wiki-consolidation.md](../record/wiki-consolidation.md); the note rules are in
[wiki-maintainer.md](../build/wiki-maintainer.md). This plan is the note writer, the
two columns it needs, and merge. What automated passes may not write as a note
is [attention-plan.md](attention-plan.md) §Noting.

## Prerequisite: show that notes are useful

Nothing has shown that an AI reading a finished day can leave notes a person
is glad to find. The last adjacent attempt, semantic entity resolution, was
deleted.

So before writing any prompt, take 3–5 dense days, **hand-write twenty notes
the way they should read**, and judge each against the note rules: does it
cite, would the article change, would you click Accept. The notes that pass
become the few-shot examples and the acceptance test for the writer. If the
twenty hand-written notes turn out to be noise, we do not build the writer. It needs a person reading real days,
so it runs on a box with real data, not the demo copy.

## The writer

`api::wiki_notes::write_machine_notes` exists — cap, cite check, log when the
cap binds — and has **no caller outside its tests**. There is no prompt, and
no production writer of machine notes: the one there was, the chat tool
`propose_narrative_identity_edit`, was removed on 2026-10-10.

Design:

- **A third pass at the end of the nightly day run**, after narration. It is
  not folded into segmentation (fragile JSON, runs before scoring) or narration
  (which compresses away the details notes are made of).
- **It asks a different question of the same material:** what does this day
  reveal about things that are not this day?
- **It reads the subjects' current articles and open notes first**, so it can
  skip a note and say why in prose. Prose is the only form that can tell two
  phrasings of one observation apart.
- **Inputs are document-shaped only:** calendar, messages, the owner's chats,
  transcriptions, and email filtered by reciprocity (has the owner ever written
  to this address?) rather than vendor labels. Signal series are never inputs.
- **`kind`:** a note disputing the article is `correction`; one about something
  the article lacks is `observation`.

Recurrence carries information — five notes about one fact mean the article
is out of date — so count repeats instead of deduplicating them. That contradicts attention-plan's
uniqueness constraint; settle it with the gold notes in hand.

## The `absorbed` exit

Nothing stamps `absorbed`. The editor must take explicit note ids and stamp
exactly those it reports using; absorption cannot be inferred from the text it
emitted. Without it, notes drain only by hand and "the bar is too low" is
unfalsifiable.

## Two columns

- **`refers_to_start` / `refers_to_end`**, both nullable: time as a range, not
  a date with a precision flag. "March" is `[03-01, 04-01)`; "after June" is
  `[06-01, NULL)`. This lets a note come due — "what is
  waiting on this week" is an overlap test.
- **`written_against_version`**, nullable, on a `correction`: the
  `app_page_versions.version_number` it contests, or a note disputing a
  sentence since deleted is unresolvable.

Claim the number with `make migration` first. The conflict link below adds
a third column, so it can go in the same migration.

## Conflicts between notes

A `correction` disputes the article. Nothing yet records that one note
disputes another. Say an open note reads "Nick said he is moving to Denver in
March", and a later day yields "Nick said the move is off". Without a link the
editor sees two notes and picks one without knowing which, or you accept both
and the article says both.

**Add `conflicts_with`**, a nullable `bigint` referencing `wiki_notes(id)`.
The writer sets it when a new note disputes an open or accepted note about
the same subject. It already reads the open notes first, so it has what it
needs to see the conflict.

What the editor does with a linked pair depends on whether the two claims are
about the same time, which `refers_to_start` and `refers_to_end` answer:

- **The ranges differ, or the newer note's sources are later and from the
  same person.** This is a change over time. The editor writes the newer
  claim and keeps the older one as part of the story ("planned to move in
  March, then called it off in October"). It does not overwrite the old fact.
- **The ranges overlap and the sources disagree at the same time**, such as
  two people saying different things in one week. The editor writes neither.
  The pair goes to the Inbox as one question, with both notes and their
  sources.

Accepting one note of a pair dismisses the other, with `resolved_by =
'human'`. Repeats are a different thing: five notes that agree are counted
(see "The writer"), and only notes that disagree are linked.

A column is enough while a note conflicts with at most one other. If the gold
notes show one note disputing several, use a small table instead: one row per
conflict, so each conflict can carry a reason and be dismissed on its own.

**Later, if the gold notes call for it:** say why each citation supports its
note. `source_refs` is a list of record URLs today. Each entry could carry a
basis: the person said it, or the records show it happened. "Nick said he is
moving" and "Nick's calendar has movers booked" support the same note with
evidence of different strength, and the editor could weigh them differently.

Where the idea comes from: the Argument Interchange Format keeps conflict as
its own link between claims (its CA node), and Graphiti marks a superseded
fact with the time it stopped being true and does not delete it. Neither is a
dependency. Both fit in plain Postgres columns.

This serves the narrative seeker most: the article keeps how something
changed, and a change is part of the story they read the wiki for.

## Merge

**People merge is built:** `api::entities::merge_people`, offered as "Same
as…?" on the person page. The absorbed row is deleted and its id kept in
`metadata.merged_from`, so an old link opens the survivor. The owner's own
person is never the one absorbed. [identity-plan.md](identity-plan.md)
supersedes this section for people.

Not built: a merge for places, organizations and objects. It has to rewrite
rows in `wiki_refs` under its `NULLS NOT DISTINCT` unique index and re-point
articles, notes, pins and project items. Candidates could arrive as a question in the Inbox. The queue once planned
for them is archived ([narrative-resolution-plan.md](../archive/narrative-resolution-plan.md)).
