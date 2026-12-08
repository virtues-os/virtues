# One wiki maintainer for every article

**Status: proposed 2026-12-08, nothing built.** The owner decided on
2026-12-08 that one skill keeps the whole wiki current: "yes, one
wiki-maintainer skill, used for all subjects and projects". This plan says
how. It covers the rename, folding the project story pass into the skill,
one rule for when an article is due, and which subjects get a first
article. The open decisions at the end each carry a pick.

It runs after [subject-cleanup-plan.md](subject-cleanup-plan.md). That plan
makes one row for each person, place, organization and object, and leaves
"which subjects get a first article" to this one. The counts below are only
right once duplicates are merged and rows nothing points at are hidden.

The owner's standing rule applies throughout (September 2026): significance
is the model's judgment over well-shaped data, never a hand-built importance
score. Code here only gathers candidates and evidence. A model decides what
is worth writing.

## What exists today

Two writers keep the wiki, on two schedules, with two due rules.

**The `wiki-editor` skill** (`skills/wiki-editor/SKILL.md`,
`skills/wiki-editor/src/main.rs`) runs every hour (`cron 0 0 * * * *`) and
ships disabled (`enabled: "false"`). Reconcile sets `enabled` from the file
only when it first inserts the row, so on every server it is off unless
someone turned it on. With it off, no subject article is ever revised.

- Its subprocess picks the article. `api::wiki_editor::due_articles`
  selects articles whose kind has a brief, whose `maintenance` is not
  `never`, that nobody edited in the last six hours, and that are either
  requested (`update_requested_at`), never written, or past a fixed rest:
  7 days for a year or object, 30 for everything else. Then
  `evidence_fingerprint` hashes counts and latest timestamps (refs for an
  entity, narrated days for a year or chapter, resolved notes, the
  subject's authored fields). An article whose hash has not moved is
  recorded and skipped.
- `MAX_PER_RUN` is 3, but the loop in `main.rs` returns after handing over
  the first article that moved. In practice one article is written per
  run, so at most 24 a day.
- The subprocess has a bare pool and no `YjsState`, so it cannot write a
  page that has a live document. It hands the agent phase the rules
  (`handover`: constitution, brief, standing rules), the article as it
  stands, and what changed (`changed_since`: a year's written-up days, a
  chapter's years). The agent phase runs on the Standard slot (a prompt
  skill with no `model` gets `standard`, `skill_templates/skill.rs`) and
  writes through the `revise_article` tool (`tools/executor.rs`), which
  needs `YjsState` and refuses an edit that loses one of your sentences.
- It never writes a first article for a person, place or organization.
  That happens only when you press write on the subject's page
  (`entity_article_gen::write_entity_article_now`, one Standard call over
  a dossier, written through the create path, which needs no `YjsState`).
  The module's header records why the earlier thresholds were removed:
  most entities cleared them, which meant unrequested model calls with
  nothing in the UI saying the box was spending.

**Project stories** run on their own tokio loop
(`api::wiki_editor::project_story::spawn`, started in
`scheduler/mod.rs`). Every 30 minutes it checks whether it is between 2 and
5 in your time zone, and if so runs `pass`: up to `PASS_MAX` (10) projects
whose records or goal moved (`fingerprint`, stored as
`app_projects.story_fingerprint`), each looked at once in 20 hours at most.
A project with no story gets `first_write`; one with a story gets `revise`,
which calls the Standard slot directly (`ask_checked`, with one retry when
`check_story` finds faults) and writes through `revise_article` in process,
where `YjsState` is at hand. This loop is on for every server, regardless
of the skill.

So today, on a real server: project stories are written and revised each
night, and no subject article exists unless you asked for it, and none is
kept current unless you also turned the skill on.

## The shape after this plan

One skill, `wiki-maintainer`, runs each night. Its subprocess does the
cheap work in code, then asks the Lite slot one question about the whole
night's candidates. Each article the judge picks is written by the agent
phase, one per run, through one door (`revise_article`). Your requests
(update now, an accepted note, the write button) skip the judge.

```
night run, once:   code gathers candidates  ->  Lite judges "enough new to write?"
                   -> picks stored as a queue on the article rows
every run:         take one article (your requests first, then the queue)
                   -> subprocess hands it over -> agent phase writes via revise_article
```

## 1. Renaming `wiki-editor` to `wiki-maintainer`

### The skill and its id

- Move `skills/wiki-editor/` to `skills/wiki-maintainer/`. In
  `skills/Cargo.toml` the bin becomes `wiki_maintainer` with the new path,
  and `run:` in `SKILL.md` follows. Bin names must be unique across the
  shared cargo target (CLAUDE.md, Builds); `wiki_maintainer` is unused.
- Claim a migration number at build time (`make migration
  NAME=rename_wiki_maintainer_skill`), modelled on
  `0150_rename_spoken_requests_skill.sql`:
  - `UPDATE app_skills SET id = 'wiki-maintainer' WHERE id = 'wiki-editor'
    AND NOT EXISTS (… 'wiki-maintainer')`. Runs follow through their
    foreign keys (`ON UPDATE CASCADE`); 0150 already moved
    `app_skill_taken`'s key to cascade.
  - The stores that keep the id by value, as 0150 lists them:
    `app_note_events.key` and `app_note_dismissals.key`
    (`skill:wiki-editor`), and `lake_objects.stream_name`.
  - Sweep `git grep "'skill:"` and the attention keys again at build time:
    a store added since 0150 may also keep a skill id by value.
- **The migration must run before reconcile.** Reconcile deletes system
  rows the catalog no longer produces (`skill_templates/former_ids.rs`
  explains the order). Without the migration, the renamed folder would make
  reconcile delete `wiki-editor` with its runs and settings and insert a
  fresh `wiki-maintainer` row. Migrations run in `database::` setup before
  `server/mod.rs` calls `reconcile_templates`; confirm that order holds on
  the build.
- **The `former_id` trap.** 0150 left `former_id` empty because the old
  name, `semantic-resolution`, was reused by a new skill, and
  `scheduler::skills::current_id` looks a former id up before a current
  one, so every request for the new pass would have gone to the renamed
  skill. Here the old name is not reused, so setting `former_id =
  'wiki-editor'` would be safe today. It still buys nothing: nothing
  outside the database holds this skill's id (it has no webhook, no page
  site block, no pin, and chat does not list it, `use_skill.rs`), and a
  stored former id blocks `wiki-editor` as a future name. Leave it empty,
  and say why in the migration's header, as 0150 does.
- **Whether the skill is on.** Today every server has it off, and project
  stories run without it. Folding stories into a disabled skill turns them
  off. Decision 1 below covers this; the migration is where its answer
  lands (`UPDATE app_skills SET enabled = true …` or not).
- Add `models: lite` to `SKILL.md`: the subprocess now calls the Lite
  slot for the judge, and `BearerClient::post_json` refuses a model call
  from a run whose skill declares no `models:`
  ([skill-rename.md](../record/skill-rename.md), item 2).

### The code's names

"A better way replaces the old way in the same change" (CLAUDE.md). The
module is the maintainer's, so it moves with it:

- `virtues-core/src/api/wiki_editor.rs` and `api/wiki_editor/` become
  `api/wiki_maintainer.rs` and `api/wiki_maintainer/`, and every
  `crate::api::wiki_editor::` path follows (`git grep -n wiki_editor`
  lists about 30 files: `chat.rs`, `day_article.rs`, `day_memory.rs`,
  `day_picture.rs`, `day_summary.rs`, `subjects.rs`, `things.rs`,
  `wiki_articles.rs`, `wiki_days.rs`, `wiki_notes.rs`, `years.rs`,
  `block_move.rs`, `page_convert.rs`, `pages.rs`, `entity_article_gen.rs`,
  `server/api/library.rs`, `server/api/wiki.rs`, `server/yjs.rs`,
  `tools/executor.rs`, `scheduler/mod.rs`, and the two web comments in
  `apps/web/src/lib/api/projectStory.ts` and `lib/wiki/lede.ts`).
- The skill name in `tools/use_skill.rs`'s test of skills chat must not
  list.
- Stored feature names in the AI call log (`project_story::FEATURE` and
  the editor's) stay as they are. They are values in rows, and renaming
  them splits a box's history in two for no reader's benefit.
- Applied migrations are not edited, so `0034_drop_always_maintenance.sql`
  keeps its comment about `wiki_editor::due_articles`.

### Docs that cite the name

Swept in the same change (`git grep -n -e wiki-editor -e wiki_editor`):

| Doc | Change |
|---|---|
| `agents/build/wiki-editor.md` | Rename to `wiki-maintainer.md`. Its project-story paragraph ("A project's story has its own writer … `pass` runs both in the small hours") is rewritten for the skill. Re-point its row in `agents/build/README.md` and the links in `agents/build/document.md`, `agents/record/article-resolution.md` and `agents/record/wiki-consolidation.md`. |
| `agents/record/article-resolution.md` | A record keeps its history, so its account of the `wiki-editor` design stays. Add one line saying the skill is now `wiki-maintainer` and link this plan's record once it ships. |
| `agents/plan/project-story-plan.md` | Its night pass section points here. |
| `agents/plan/attention-plan.md`, `resolution-pipeline-plan.md`, `wiki-notes-plan.md`, `agents/archive/narrative-resolution-plan.md` | Plans name the skill in passing; update the name. The archive keeps its text. |
| `docs/understand/glossary.md` | The manual says "If you turn on the Wiki Editor". The manual publishes from `main` and claims only what ships, so this changes in the release that ships the rename, with the UI copy (decision 5). |
| This plan | Deleted when the work ships, leaving a record and the manual page. |

## 2. Project stories inside the skill

### What moves

- `project_story::spawn`, `NIGHT_HOURS` and `LOOK_AGAIN_HOURS` are deleted,
  with the `spawn` call in `scheduler/mod.rs`. The skill's own schedule
  replaces the loop.
- `pass`'s candidate query becomes one of the subprocess's candidate
  sources (section 3). `fingerprint`, `mark_checked`,
  `story_fingerprint` and `story_checked_at` stay: they are the project's
  evidence fingerprint and need no new column.
- `gather`, `run_task`, `check_story`, `with_marks`, `with_sources` and
  `sources_in` stay as they are. The subprocess calls `gather` and
  `run_task` to build the hand-over. The project brief (`prompts/wiki/
  project.md`) is handed over the way `handover` hands every brief, so
  `brief_for("project")` returns it and the registry's "three kinds have no
  brief" rule loses project from its list.
- `first_write`, `revise` and `ask_checked` are deleted once the agent
  phase writes stories (below). `write_now`, the page's button, becomes a
  request (decision 4).

### The constraint

A story revision has to go through `revise_article`, which needs the live
document layer (`YjsState`). The skill's subprocess does not have one. That
is why the editor's subprocess stops at choosing the article and why the
story pass was a tokio loop inside the server. Three ways through it:

**A. The agent phase writes stories, through `revise_article`.** The
subprocess hands over the project's records with their marks (`r1`, `r2`)
exactly as `run_task` prints them today. The agent phase writes the story
with marks and calls `revise_article` with `subject_type = project`. The
tool's server half does what `revise` and `first_write` do now:

1. Read the run's mark list. The subprocess stores it when it hands the
   project over, as `wiki_articles.marks` (the URLs in mark order) or, for
   a project with no article yet, on `app_projects`. A mark is a position
   in one run's list, so the tool refuses a list older than the run.
2. `check_story` on the text. A fault comes back to the agent as a
   refusal, as a lost sentence of yours does today. This replaces
   `ask_checked`'s one retry with the agent's own turn.
3. `with_sources`, then `revise_article`, or the create path when the
   project has no story yet.

- Gains: one writer and one door for every kind. The agent phase's prompt
  says the same thing for a project as for a person. Faults are fixed in
  the turn where they happen. Nothing new reaches out of the subprocess.
- Costs: an agent loop sends the tool list and the system prompt on each
  step, so a story costs more input than one completion. A story needs no
  research, so the agent should finish in one or two steps; `SKILL.md`
  says so for this kind. `revise_article` grows a project branch, and the
  marks need somewhere to live between the two phases (one nullable
  column).

**B. The subprocess calls a server endpoint.** The subprocess does the
whole of today's `pass` except the write, then posts the checked text to
the server (`POST /api/projects/:id/story` exists, for the button), which
writes it with `YjsState`.

- Gains: today's tested code moves nearly unchanged, and a story costs one
  completion.
- Costs: no skill subprocess calls back into the server today. This would
  be the first channel from a sandboxed subprocess to the owner's API. The
  console socket treats a local caller as the owner
  ([local-access-plan.md](local-access-plan.md)), so the subprocess would
  hold owner rights for one write. It also leaves two write paths: the tool
  for subjects, the endpoint for stories.

**C. An outbox the runner applies.** The subprocess writes the checked
text to a pending row; the skill runner, which runs inside the server and
holds `YjsState` (`RunnerDeps`), applies pending rows after the subprocess
phase.

- Gains: one completion per story, no new channel out of the sandbox.
- Costs: a special case in the generic skill runner for one skill, and
  still two write paths.

**Pick: A.** One door for every article is what the owner's "one skill"
asks for, and it adds no new route out of the sandbox. The extra input per
story is bounded by the run limit and by the story needing no research.
The six invented runs in `virtues-core/tests/fixtures/
project_story_eval.json` are re-run through the agent phase before the
loop is deleted, and the loop stays until they pass at least as often as
they do through `ask_checked` today.

### First articles go through the same door

`revise_article` refuses a subject with no article (`NotFound`). Under A
it creates one instead, through the create path that needs no live
document, when the subject exists and has a brief. That makes the agent
phase the only writer of a first article too:

- An entity's first article stops being a one-shot call in
  `entity_article_gen.rs`. Its dossier becomes the hand-over for a FIRST
  WRITE, which the subprocess already distinguishes (`machine_text` is
  NULL).
- No empty article row is made ahead of the write, so a project whose run
  finds "nothing to write" still has no story, as today.

## 3. One due rule for every kind

### The rule

An article is written when there is **enough new to write**, judged each
night by the Lite slot over what changed. In order:

1. **Your requests skip everything below.** `update_requested_at` (update
   now, an accepted note) and the write button are taken on the next run,
   at any hour.
2. **Eligibility, in code, as today.** Maintenance is not `never`, and
   nobody edited the article in the last six hours.
3. **Movement, in code.** The article's fingerprint differs from the one
   stored at its last look: `evidence_fingerprint` for subjects,
   `project_story::fingerprint` for projects. Nothing that has not moved
   reaches a model. This is what keeps a large wiki cheap.
4. **A short rest, in code.** An article written in the last 3 days is
   left for later (decision 3), so a busy subject is not rewritten every
   night while its week is still happening. The 7- and 30-day rests go.
5. **The judge, once a night, Lite.** Every candidate that passed 2 to 4
   is put in one list. Each line carries the article's kind, its title, its
   opening line (`lede`), and a digest of what moved since its last look:
   for a person, place, organization or object, the number of new records
   and the `reason` of each new about-link; for a year, the opening lines
   of newly written days; for a chapter, the years whose articles changed;
   for a project, one line per new record (`run_task`'s own lines, without
   the full text). First-article nominees (section 4) are in the same list.
   The Lite slot answers, for each line: write or leave, with a sentence
   saying what a revision would change. The prompt names the failure it
   exists to prevent: "more of what the article already says is not a
   reason to write".
6. **The picks become a queue** on the article rows (a nullable
   `judged_due_at` and the judge's sentence), at most the night's cap
   (decision 2), ordered by the judge. The judge's sentence goes into the
   hand-over as "why you were woken", which also answers the agent's first
   question and saves it research.
7. **Every candidate the judge saw records its look** (`record_pass` /
   `mark_checked`), so an unchanged article is not judged again tomorrow.

`SKILL.md`'s rule that the agent may still decide to leave an article
alone stays. The judge decides what is worth a look; the writer decides
whether a sentence changes.

### When it runs

The schedule stays one cron in `SKILL.md`. The first run after 2 am in
your time zone gathers and judges; every run takes one article from the
top of the queue (your requests first). Check at build time whether skill
cron is read in your time zone (`agent/skill_runner.rs` has `home_zone`);
if it is UTC, the subprocess keeps the night check that `spawn` does today.

Pick: every 15 minutes between 2 and 6 am, and hourly the rest of the day
for your requests only. With a cap of 8, the night's queue empties by
about 4 am, and a request you make at noon waits under an hour, as now.

### What it costs

Counted in calls and in the repo's own limits. Prices are not written
here.

- **The judge:** one Lite call a night, more only past about 40 lines
  (split into calls of 40). A line is about 100 to 200 tokens, so a busy
  night is under 10k tokens of input and a few hundred of output. A night
  where nothing moved makes no call.
- **Writes:** at most the night's cap of agent runs, each bounded by the
  run limit in `SKILL.md` (`$0.6 per run` today). The worst night is the
  cap times that limit. Today's worst day is 24 runs at the same limit
  plus 10 story projects at up to two Standard calls each, so the cap
  lowers the ceiling.
- **Typical:** most nights, most articles have not moved, and step 3 drops
  them for nothing. On a server with a few months of records, expect a
  handful of candidates and one to three writes a night. Measure this on
  a server after slice 4, before choosing the cap for release.
- **What it no longer spends:** the hourly drift check (one query per
  candidate, every hour) becomes once a night, and the tokio loop's 48
  wake-ups a day go.

## 4. Which subjects get a first article

Today a person, place or organization gets an article only when you press
write. Under this plan the night run may nominate subjects with no
article, and the judge decides. Code's bars only nominate; they never
decide alone, and they are set low enough that the judge has real choices
and high enough that the list stays short.

All bars count after subject cleanup: merged rows count once, hidden rows
and the row that is you are left out, and a subject with no name is
never nominated.

| Kind | Nominated when | Read from |
|---|---|---|
| Person | Records on at least 8 distinct days in the last 12 months, counting refs where they sent, received, attended or are the subject of an about-link. A contact card alone counts nothing. | `wiki_refs` (roles `sender`, `recipient`, `attendee`, `about`) |
| Place | Named (`wiki_places.is_named`), and visited on at least 3 distinct days. An unnamed place is a question for [place-questions-plan.md](place-questions-plan.md), not an article. | `is_named`, refs with role `location` |
| Organization | Has a relationship: an employer or other `relationship_type` you set; a merchant in at least 3 distinct months; or someone there you wrote to. A sender of one-way business email is not enough. | `wiki_orgs.relationship_type`, refs with role `merchant`, outbound messages |
| Object | Already has a page you seeded with a sentence (as today), or about-links from at least 3 distinct conversations. | `wiki_things`, refs with role `about` |
| Year | Every year with at least 20 written-up days. A year page is structure, not a judgment. | `wiki_days.narrated_at` |
| Chapter | Every chapter you drew. | `wiki_chapters` |
| Project | Every project with a record, as `pass` does today. | `wiki_project_records` |

**Recent salience, from local signals.** A subject below its bar is also
nominated when something recent makes it stand out:

- **A burst of about-links.** At least 3 about-links on distinct
  conversations within 7 days, when its weekly rate over the previous 3
  months was under one. Example: an invented landlord, David Okafor, is
  mentioned once a season, then in four conversations in a week about a
  lease.
- **Being away from home.** A named place, or a person or organization
  seen there, on a day your location records sit outside your home city
  (`app_user_profile.home_city`, `home_place_id`). Trips are rare and
  remembered, and their places rarely clear a visit-count bar.

**The judge decides.** Nominees go into the night's list with their
counts and the reasons of their latest about-links, and the prompt asks
whether a person reading their own wiki would want a page here. At most 3
first articles a night (decision 2), so a first run on a large record
fills the wiki over weeks.

**Your choice wins.** A subject whose article you deleted, or whose
maintenance you set to `never`, is never nominated again. Deleting a first
article the maintainer wrote records that as a removal, so the same
subject is not written again next week.

The numbers in the table are starting points. Slice 5 measures how many
subjects each bar nominates on a server with real records, without
copying any of them into the repo, and sets the bars so a night's
nominees fit one judge call.

## Personas

**Narrative seeker (primary).** Gets articles they did not have to ask
for: the people, places and eras of their life written up with care, and
kept true as things change. Today they get none unless they find the write
button. The judge's "more of the same is not a reason" keeps prose from
churning, which matters most to the person who reads it.

**Quantified self (primary).** Gets articles whose numbers are checked
(`SKILL.md` already tells the writer to check "the first in months" with
`sql_query`), and project stories that keep running each night. The bars
in section 4 are counts from their own records, so what earns a page
follows what they did. Nothing in the default reply or chart changes.

**Tech prosumer (secondary).** Gets a wiki that fills itself overnight,
with a history of what changed and why on every page. That is something
worth showing. One skill in the Skills list with one switch is easier to
understand than a skill plus a hidden loop.

**Recovery (tertiary).** The maintainer sends no notification and keeps no
count of how long since anything. Articles appear and change quietly. A
place or person tied to a setback is written by the same constitution
(observe, never infer), and the owner can switch any article off or delete
it, which also stops it being nominated again. Nothing here adds a streak,
a lapse nag or an overdue alarm.

**Data sovereign (tertiary).** The judge is a new kind of request: each
night it sends titles, opening lines and change digests of many articles
to the Lite slot in one call. That is less text per article than a write,
but it covers more subjects. It goes into
[privacy-boundary.md](../build/privacy-boundary.md) and the manual's page
on what leaves the server, in the same change that adds it. The skill's
run log already shows each run's spend.

## Slices

1. **Rename.** Folder, bin, migration, module, docs. No behavior change.
   The skill stays as it is on each server.
2. **One door creates.** `revise_article` creates a missing article
   through the create path; the subprocess hands over a FIRST WRITE for an
   entity with the `entity_article_gen` dossier. The write button runs the
   skill for that subject (decision 4).
3. **Stories through the agent phase.** The project branch of
   `revise_article` (marks, `check_story`, `with_sources`), the story
   hand-over in the subprocess, the six eval runs through the agent phase.
   The tokio loop still runs.
4. **The judge and the queue.** Candidates from every kind, the Lite call,
   `judged_due_at`, the night schedule, and the cap. Turn the skill on per
   decision 1. Delete `project_story::spawn` and `first_write`, `revise`,
   `ask_checked`. Privacy boundary and manual updated.
5. **First-article nominees.** The bars, the two salience triggers, the
   removal memory. Measure on a real server; set the bars and the cap.

Slices 1 and 2 can ship alone. Slice 4 is the one that changes what every
server spends, so it waits for the measurement in slice 5's method run
against slice 4's candidates.

## Open decisions

1. **Is the skill on by default?** Every server has `wiki-editor` off
   today, and project stories run anyway. Folding stories in means a
   server that keeps the skill off loses them. **Pick:** ship
   `wiki-maintainer` enabled, and have the migration turn it on for every
   server. No server can tell "off by choice" from "off as shipped", and
   the header of `entity_article_gen.rs` records the earlier fear
   (unrequested spending with nothing in the UI) that the nightly cap and
   the run log now answer. This reverses the "the gate is consent" rule in
   that header, so it is the owner's call.
2. **The nightly caps.** **Pick:** 8 writes a night, of which at most 3
   are first articles, plus your requests uncapped. Revisit after the
   slice 5 measurement.
3. **The short rest.** **Pick:** 3 days between editions of one article
   unless you request one. Without it, a subject in the middle of a busy
   week is rewritten each night of that week.
4. **The write buttons.** Today the entity button writes at once
   (`write_entity_article_now`) and the project button too (`write_now`).
   Under pick A both would request the article and run the skill now,
   which takes a minute or so instead of seconds. **Pick:** request and
   run now, with the page showing that the article is being written. One
   writer is worth the wait.
5. **The name people see.** The UI says "the wiki editor" in the article
   colophon and the object page (`EntityArticleSection.svelte`,
   `ThingPage.svelte`), and the manual says "Wiki Editor". The Skills list
   will say `wiki-maintainer`. **Pick:** "the wiki maintainer" everywhere a
   person reads it, changed in the release that ships the rename, so one
   thing has one name. Check `agents/build/ontology.md` first and add the
   word there.
6. **Days.** The day page has its own writer and no brief, and stays
   outside this skill. **Pick:** leave it out; "every wiki article" here
   means every kind with a brief.
