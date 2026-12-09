# The wiki maintainer — constitution and briefs

How the prompts that write the wiki's prose are organized, and what must
stay true when you change them. The "constitution" is the shared prompt
every article uses; a "brief" is the per-kind prompt added after it. The
design is [agents/record/article-resolution.md](../record/article-resolution.md).

## Where the prompt files live

The prompts are `.md` files beside the code, compiled in with
`include_str!` (`virtues-core/src/api/wiki_maintainer.rs`,
`api/subjects.rs`), so the text people review is the text that runs.

| file | what it is |
|---|---|
| [`virtues-core/prompts/wiki/constitution.md`](../../virtues-core/prompts/wiki/constitution.md) | the rules that never vary, shared by every article |
| [`virtues-core/prompts/wiki/year.md`](../../virtues-core/prompts/wiki/year.md) | the brief for a year |
| [`virtues-core/prompts/wiki/chapter.md`](../../virtues-core/prompts/wiki/chapter.md) | the brief for a chapter, an era the person drew |
| [`virtues-core/prompts/wiki/thing.md`](../../virtues-core/prompts/wiki/thing.md) | the brief for a `wiki_things` subject (an object in the ontology, still called a thing in code) |
| [`virtues-core/prompts/wiki/entity.md`](../../virtues-core/prompts/wiki/entity.md) | the brief for a person, place or organization |
| [`virtues-core/prompts/wiki/project.md`](../../virtues-core/prompts/wiki/project.md) | the brief for a project's story |

A system prompt is **constitution + brief**, concatenated, plus the active
`wiki_rules`. The turn's opening message carries the subject, its authored
fields, the person's sentences and removals, what changed since the last
edition, and the tool budget.

Rules:

- **Never paraphrase a prompt into a doc.** Two prompts that restated one
  policy in different words drifted apart, and nobody noticed until the
  prose came out wrong.
- **A rule for every article goes in the constitution. A rule about what one
  kind of page looks like goes in its brief.** "Don't infer" in a brief
  belongs in the constitution.
- **Two kinds have no brief in the registry, and `brief_for` returning
  `None` enforces it in code.** Your page (`narrative_identity`) belongs to
  the person, is written in the first person, and the editor may not touch
  it. The day has its own narrate prompt. A model can weigh a prompt rule
  against its other rules; it cannot work around a brief that does not
  exist.
- **A project's story is handed its records.** Each sentence rests on a
  record filed in the project, so `api::wiki_maintainer::project_story`
  gathers them (`gather`), and `hand_over` prints them with a mark each
  (`agent_task`) and stores the run's list on the project (`story_marks`).
  The `revise_article` tool sends a project to `revise_story`, which checks
  the marks against that list (`check_story`), turns them into links and
  writes through the same door as every article. The plan was
  [project-story-plan.md](../plan/project-story-plan.md). Its six invented
  runs are in `virtues-core/tests/fixtures/project_story_eval.json`;
  `cargo test -p virtues --lib score_the_agent_phase -- --ignored
  --nocapture` runs them through the skill and needs the skill reconciled
  and a model key (`VIRTUES_API_KEY` on a dev box).

## When an article is written

The `wiki-maintainer` skill runs every 15 minutes from 2 to 6 am in your
time zone, and whenever a request starts it. Each run hands its agent phase
one article, in this order (`skills/wiki-maintainer/src/main.rs`):

1. **A Write button:** a first article for a person, place or organization,
   or a project's story (`app_article_requests`).
2. **An article asked for:** update now, an accepted note, a new thing
   (`wiki_articles.update_requested_at`, `due_articles`). A request whose
   evidence has not moved since the last look writes nothing.
3. **The night's queue**, on scheduled runs only. The first scheduled run
   of a night judges it (`api::wiki_maintainer::night`): every article and
   project whose fingerprint moved since its last look is one line for the
   Lite slot (kind, title, opening line, what moved), under
   [`judge.md`](../../virtues-core/prompts/wiki/judge.md), in calls of 40
   with one more to rank the picks of several calls. At most 10 picks are
   queued (`app_wiki_queue`), first articles getting up to 3 of the slots
   before revisions. Each later run takes the top of the queue, with the
   judge's sentence as the reason it was woken. A candidate the judge left
   records its look, so it is judged again only when its evidence moves.

The night's list also holds **nominees**: subjects with no article that
clear their bar (`night::nominees`). A person seen on 8 days of the last 12
months, a named place you were at on 3 days, an organization that is more
than a shop or that you paid in 3 different months, a year with 20 days
written up. A burst of conversations about a subject, or a trip far from
home, brings one up below its bar. A nominee the judge left
(`app_subject_looks`) comes back only when its count doubles, or after a
week when a burst or trip fires again. Deleting an article records a
removal, and a removed subject is never nominated again until you press
Write on its page. Nothing is nominated while a source is on its first
import. Chapters and things get their page when they are made, so they
reach the night as revisions.

## Decisions already made

- **Second person, past tense.** The wiki has its own style; no house style
  governs it. An article addressed to you can sound like a report on a
  subject. The answer to that is the observe-never-infer rule and avoiding
  flattery. Do not switch to the third person.
- **The three points of view are intentional.** A day is second person. A
  person, place or organization page is third person about its subject and
  second person about the owner. Your page is first person, written by the
  owner, and is **never** edited by the machine.
- **The editor edits; it does not rewrite.** A whole-document rewrite in a
  CRDT discards concurrent edits and makes every revision a 100% diff, which
  tells the person nothing about what changed.

## Changing a prompt

1. Edit the `.md`. The constants pick it up at build time.
2. **Read the diff the way the model will.** The model follows a sentence
   written as advice as if it were a rule.
3. A changed constitution does not fix written articles. Use the bulk
   `update_requested_at` path to re-edit one level of the hierarchy on
   purpose, or leave them. An article is not wrong because the rules
   improved.
4. Every box gets the new text on upgrade and applies it to pages that
   already exist, so treat a prompt change like a migration.

## Articles stored as block pages

An article becomes a block page when the server first builds its live
document (`api/block_move.rs`, `first_open`, behind
`VIRTUES_TREE_ARTICLES=1` with block pages on), or in the conversion run.
The editor does not change: it reads the article as markdown and returns the
whole revised article as markdown. The server's half of `revise_article`
keeps these rules:

- **Read the page first, the article's row after.** Building the document
  can move an unopened article, and the move rewrites its edition
  (`block_move::rebase`). Reading the row first would diff against an
  edition that no longer exists.
- **The model's text becomes a draft** (`YjsState::draft`), converted as an
  article (`parse_article_markdown`). The draft's text is the blocks'
  export. Markdown the contract refuses is an `InvalidInput` back to the
  agent, with nothing written.
- **The invariant runs on the draft, never the raw text**, and compares
  sentences by key (`sentence_key`: escapes and character references read as
  their characters, whitespace collapsed). The export writes `R\&B` where
  the model wrote `R&B`; compared raw, the owner's sentence would read as
  lost.
- **The edition is the draft's text, recorded before the write**
  (`record_edition`). The write is `YjsState::write_draft`, block by block
  (`virtues_document::revise_ops`), so an unchanged block keeps its items
  and any caret in it, and a block changed a little is patched in place and
  keeps its id. If the write leaves other text than the draft, what it left
  is recorded instead, and logged.
- **"Has the owner changed it?" re-projects both sides**
  (`block_move::as_compared`), so a release that writes an escape or a list
  marker differently changes no answer. The day page's `has_your_edits` and
  the picture's `edition_follows` compare the same way. A pending suggestion
  of the owner's reads as `{--…--}{++…++}`, never as decided, so a sentence
  under it is theirs and the invariant keeps it.
- **The owner's pending suggestion is theirs to decide.** The draft keeps a
  suggestion the model carried back as the page has it. A revision that
  would change or drop a block with one is refused with nothing written
  (`suggestions_taken`), and the model is told to keep that paragraph. A
  suggestion the model writes of its own comes in accepted. The owner's
  rewrite of a day page is refused before its writer runs while the page has
  a pending suggestion (`pending_suggestion`).
- **A revert of a block article goes by blocks** (`pages::restore_version`).
  A version from before the article had blocks is converted as an article
  with its pending suggestions kept, `machine_text` is left alone, and the
  restore stamps `last_human_edit_at`.
- **Find/replace (`apply_text_edit`) is refused on a block page.** Its
  anchors are markdown the page does not have.

## Notes, and what may not be a note

A `wiki_notes` row is the only way the machine can propose a change to the
person's wiki: a cited proposal about a subject, which a person accepts or
dismisses. The nightly writer is not built
([wiki-notes-plan.md](../plan/wiki-notes-plan.md)). These rules apply to it
and to anything else that writes a note.

- **Cite or reject.** A machine note without `source_refs` cannot exist:
  `wiki_notes_machine_must_cite` is a CHECK, and `write_machine_notes`
  refuses it by name first. A cited note is useful even when wrong, because
  it can be checked in seconds. A citation points to a source row; restating
  the model's reasoning is not a citation.
- **Only a pass that read a whole session writes one** (a finished day, a
  whole chat). Never a sweep over isolated rows: a fragment cannot tell
  sarcasm from a statement, or when something was said from when it
  happened. That failure is why semantic entity resolution was removed.
- **If it's about today, it isn't a note.** "You had coffee with Maya" is
  the day. "Maya mentioned she's leaving in March" is a note, because March
  isn't today.
- **If the article wouldn't change, it isn't a note.** The writer is handed
  the current article of each subject in play. Silence is the default.
- **The writer never writes `wiki_refs`.** Not at low confidence, not
  flagged. The graph is written by code and by you. The one exception is
  the per-conversation read's `about` links, which each give a reason and
  can be removed from the subject's page
  ([resolution-pipeline-plan.md](../plan/resolution-pipeline-plan.md),
  decision 4).
- **Notes never expire.** They are removed only when `accepted`, `dismissed`
  or `absorbed`, by an event and never by a timer.
- **An accepted note asks for the article.** Accepting one sets the
  article's `update_requested_at`, so the editor's next pass takes it
  instead of waiting out its rest (`wiki_notes::resolve_note`). A new ref
  asks for nothing: it moves only the evidence fingerprint, or a frequent
  contact's article would be rewritten every hour.
- **Volume is capped in code** (`MAX_NOTES_PER_RUN`), and the cap logs when
  it is reached. If the cap is hit because the quality threshold is too low,
  raise the threshold and leave the cap.

## Events are not article subjects

`wiki_events` carries its own summary and may be a note's subject. It never
gets an article, a revision history or a maintenance setting. Articles are
only for things a person would name, which keeps their number bounded. Do
not add `event` to `wiki_articles.subject_type` or give it a brief.

## Do not add prompts that nothing calls

A brief or a maintenance function that nothing calls looks like working
code and does nothing. **Do not add a brief for a subject kind until
something runs it.**
