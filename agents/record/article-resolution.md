# Article resolution

Built 2026-09-15/16. Every subject of the wiki gets an article, one editor
writes and maintains all of them, and the person can always overrule the
editor without having to maintain the article themselves. This replaced the
wiki plan's one-pen rule ([wiki-consolidation.md](wiki-consolidation.md)).
The prompts are in [agents/build/wiki-maintainer.md](../build/wiki-maintainer.md).

## A year is an article of its own

An earlier model folded day summaries upward into weeks, months and years.
It was dropped because each day already has a page. A year article says
what is only true at the scale of a year, and folding day summaries cannot
produce that.

## The first draft is one-shot and revision is agentic

A first draft is one model call with everything in the prompt, because
there is no existing text to respect and nothing to go looking for. A
revision is an agent loop with tools: it must read the current article, find
what is new, decide whether anything changes, and make a small edit, and
none of that is known in advance.

Since 2026-12-08 an entity's first article is written by the agent phase
too, through `revise_article`, from the same dossier, when someone presses
Write ([wiki-maintainer-plan.md](../plan/wiki-maintainer-plan.md), slice 2).

A thing (called a story until 2026-11-16) is why revision needs an agent. A
day has its events, a year its days, a person the records that mention them.
No record points at a thing, so the only way to write about one is to search
the owner's data. Designing for that kind first is why there is one editor.

The editor is the `wiki-editor` skill. Its subprocess (`skills/wiki-editor/src`)
picks the article and hands over what changed. The agent phase, which has
the live document layer, researches and writes. The subprocess has a bare
pool and no `YjsState`, so the next CRDT save would discard an edit it made.
On 2026-12-08 the skill was renamed `wiki-maintainer` (`skills/wiki-maintainer/`,
migration 0169), the first slice of [wiki-maintainer-plan.md](../plan/wiki-maintainer-plan.md).

The agent returns the whole revised article through `revise_article`. The
server diffs it against the live text, checks it, and applies only what
changed. A refused edit comes back as a tool error the agent can act on in
the same turn. Chat's `edit_page` was rejected for the editor because it
will apply an edit that paraphrases the person's sentence.

The system prompt is one constitution shared by every article, one brief per
subject kind, and the person's active `wiki_rules`
(`virtues-core/prompts/wiki/`). Articles are written in the second person.

## Owner edits never turn off machine maintenance

People want to fix a sentence without becoming responsible for the page.
The earlier design froze an article for good on the first human edit. The
server now enforces one rule, computed from the editor's own last output
(`machine_text`):

```
diff(live_text, machine_text) = exactly what the person did since
```

Sentences the person inserted join `theirs` and sentences they deleted join
`removed`. `check_edit` refuses a machine edit unless every sentence in
`theirs` survives word for word and nothing in `removed` has come back. The
rule protects the exact text. Where a sentence sits is the constitution's
job, and the person's answer to a bad placement is revert.

An audit ruled out deriving provenance from version history: a version
row's author names the next edit, and the version cap prunes the oldest
human sentence first.

## Three checks before any model call

1. **Eligible.** `maintenance` is not `never`, and no human edit in the last
   six hours.
2. **Due.** The person asked for an update, or the article was never
   written, or it is past its interval: 7 days for a year or a thing, 30 for
   everything else.
3. **Drifted.** The evidence fingerprint moved. It is a sha256 over counts
   and latest timestamps of what the subject rests on: an entity on its
   refs, a year or a chapter on its narrated days.

A thing rests on nothing measurable, so it is revised when the person asks
or accepts a note. A pass that changes nothing still stores the new
fingerprint, or a broken article would run again every hour.

## Subject kinds

`api/subjects.rs` is the one registry. The editor has a brief for six of the
eight kinds.

| Kind | First version | Maintained by the editor |
|---|---|---|
| day | nightly, one call | No. The owner's "Rewrite this page" writes a whole new first draft when they ask (`day_summary::rewrite_day_page`). |
| year | one call (`years::write_year_article`) | yes |
| thing | the person's own sentence | yes, when asked |
| chapter | seeded from the interview | yes |
| person, place, organization | the agent phase, only when someone asks (`entity_article_gen::dossier`, through `revise_article`) | yes |
| life (`narrative_identity`) | the interview write-up | Never. The only channel is a note. |

`brief_for` returns `None` for the day and the life, so code enforces both
exclusions.

Still open: the life page is keyed `narrative_identity` instead of the
owner's own person row, and the day's revision does not go through the
editor.

## Failure classes found during the build

- **A column with a reader and no writer shows a believable zero.** A `NULL`
  shows as a gap someone notices. A zero is a number someone believes, and
  the article model was fed such zeros as fact. Migration 0025 dropped every
  wiki column in that state.
- **A queued write can be discarded.** Any cache whose empty state falls back
  to another source must write through. The first edit to every article was
  lost: the save waited on a debounce and the document was reseeded.
- **A config key that parses into the wrong place fails silently.** The
  `agent` prompt sat below a TOML table header, parsed as a key of that
  table, and the agent phase never ran. A second shipped skill had the same
  fault.
- **An allow-list is part of a tool's definition.** `revise_article` existed
  and was missing from the skill-run allow-list, so the agent used
  `edit_page` and skipped every check.
- **The first draft must record its own output.** Without `record_edition`
  the next revision would diff against nothing, mark the whole article as
  the person's, and freeze it. A missing `machine_text` means unknown.
- **The model copies example ids from its prompt.** `check_links` resolves
  every link before an edit is applied.
- **Input written in the third person pulls the article's voice with it**,
  more strongly than a rule forbidding it.
- **A research budget with no handover is spent finding known material
  again.** The subprocess now hands over what changed.
- **Editing an applied migration stops every server at boot.** Even a
  comment fix changes the checksum `sqlx::migrate!` checks.

## Structural decisions

- **Adding a subject kind means adding a row** to `api/subjects.rs`. The
  facts were in ten places before, and adding chapters missed three. Tests
  compare the registry with the schema's CHECK and the client's `links.ts`.
- **A kind and its id prefix are different values.** `organization` is the
  schema's word and `org_` starts the id. A lookup keyed on the wrong one
  returns zero rows and no error.
- **"Entity" names three of the kinds.** `wiki_refs.entity_type` allows
  person, place and organization, because a data row can only point at an
  entity. Aligning it with the subject list would be wrong.
- **Components use the API types.** Optional fields on a converted "page
  type" type-check and render as nothing. Keep a converter only when it does
  work the caller would otherwise do, as `apiToDayEvent` does.

Migrations 0022 to 0025 carried this. 0024 and 0025 drop columns, so their
release could not roll back. The skill ships disabled, runs hourly when on,
and takes at most three articles per run (`MAX_PER_RUN`).

## Editions record the block export (2026-10-11)

Articles became block pages
([document-contract-plan.md](../plan/document-contract-plan.md), slice 6).

- **The edition is the page's exported text.** The export escapes and orders
  text differently from what a writer sent, so a writer that recorded its
  own markdown would make every article look owner-edited.
- **The move to blocks rebases the edition in the same transaction**
  (`block_move::rebase`). A sentence of the owner's that the export cannot
  place keeps the article in markdown.
- **Each comparison converts both sides** (`block_move::as_compared`).
  Pinning the export format and re-recording editions when it changes was
  rejected: one missed pass would freeze every article.
