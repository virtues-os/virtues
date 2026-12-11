# One wiki maintainer for every article

**Status: decided 2026-12-08; slices 1 to 5 built on wave, not run on a
server.** All six decisions were answered the same day. The owner decided on
2026-12-08 that one skill keeps the whole wiki current: "yes, one
wiki-maintainer skill, used for all subjects and projects". This plan says
how. It covers the rename, folding the project story pass into the skill,
one rule for when an article is due, and which subjects get a first
article. The decisions at the end record the owner's answers.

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
  off. Decision 1: the migration turns it on
  (`UPDATE app_skills SET enabled = true WHERE id = 'wiki-maintainer'`).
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
| `docs/understand/glossary.md` | The manual says "If you turn on the Wiki Editor". The manual publishes from `main` and claims only what ships, so this changes in the release that ships the rename, with the UI copy (decision 4). |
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
  brief" rule loses project from its list. That waits for slice 4: with a
  brief, `due_articles` would hand a story to the revision path, which has
  no marks, while the loop still writes stories.
- `first_write`, `revise` and `ask_checked` are deleted once the agent
  phase writes stories (below). `write_now`, the page's button, becomes a
  request (decision 6).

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
   project over, on `app_projects.story_marks` (migration 0172), whether
   or not the project has a story yet: each record's page and kind, in
   mark order. A mark is a position in one run's list, so the list is
   cleared once the story is kept, and a call with no list waiting is
   refused.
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
   reaches a model. This is what keeps a large wiki cheap. The 7- and
   30-day rests go, and no other minimum rest replaces them (owner,
   2026-12-08). What stops a subject in a busy week being rewritten every
   night is the judge's "more of the same is not a reason" and the
   writer's own choice to leave an article alone.
4. **The judge, once a night, Lite.** Every candidate that passed 2 and 3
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
5. **The picks become a queue** on the article rows (a nullable
   `judged_due_at` and the judge's sentence), ordered by the judge, and
   the night takes as many as its cap allows (section 3, "The nightly
   cap"). The judge's sentence goes into the hand-over as "why you were
   woken", which also answers the agent's first question and saves it
   research.
6. **Every candidate the judge saw records its look** (`record_pass` /
   `mark_checked`), so an unchanged article is not judged again tomorrow.

`SKILL.md`'s rule that the agent may still decide to leave an article
alone stays. The judge decides what is worth a look; the writer decides
whether a sentence changes.

### The nightly cap

At most 10 writes a night (owner, 2026-12-08: "Maybe make 10 and 3?").
Your requests do not count against it. The 10 are filled in this order:

1. First articles get up to 3 slots when the judge picked any, so
   revisions on a busy record never stop new pages entirely.
2. Revisions take the remaining slots.
3. Any slot revisions leave empty goes to further first articles.

So 3 is the share first articles always get, not a ceiling. On a
settled server, where most nights have a few revisions, the wiki gains
up to 3 pages a night. On a new server, where nothing has an article
yet and so nothing needs revising, first articles take all 10.

### The first days on a new server

A new server is the case where the rule above is under the most
pressure. Setup imports years of history in its first hours and days,
so on the first night almost every subject clears its bar at once and
no article exists yet.

- **The backlog is judged once, not every night.** The first night may
  have a few hundred nominees. They go to the judge in calls of 40, and
  a last Lite call ranks the picks of those calls into one queue,
  because rankings from separate calls cannot be compared. Each nominee
  the judge saw records its look, so a rejected one comes back only
  when its count doubles. That is a few Lite calls, once.
- **The queue then drains at 10 a night**, since there is nothing to
  revise yet. A first month writes up to about 300 pages, the ones the
  judge ranked highest first.
- **Bars and triggers read when things happened, not when they arrived.**
  The bars count distinct days by `occurred_at`, so a backfilled year of
  messages counts the way it would have counted live. The burst trigger
  in section 4 also reads `occurred_at`: an import puts hundreds of
  about-links on one evening, and read by `created_at` every subject
  would look like a burst.
- **Wait for the import.** The night run nominates no first article
  until the first sync of each connected source has finished, so the
  judge never ranks a half-imported record. Built as: every enabled
  source with a credential has a successful run that started at least
  2 days ago (`app_skill_runs`). A source added more than 14 days ago
  stops counting, so one that never runs well does not hold the night
  back for good.
- **Years and chapters come later anyway.** A year's bar is written-up
  days, and day narration of the imported history runs at its own pace,
  so year articles arrive as their days are written.

### When it runs

The schedule stays one cron in `SKILL.md`. The first run after 2 am in
your time zone gathers and judges; every run takes one article from the
top of the queue (your requests first). Skill cron is read in your time
zone (`scheduler::resolve_schedule_tz`), so the subprocess needs
no night check of its own.

Built: every 15 minutes between 2 and 6 am (`cron 0 */15 2-5 * * *`). A
skill has one cron, so "hourly the rest of the day for your requests" became
starting the skill at each request instead: the Write buttons already did,
and accepting a note and naming a thing now do too
(`server::api::wiki::start_maintainer`). A request that fails to start the
skill waits for the night. Ten writes empty the night's queue by about 5
am.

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
  plus 10 story projects at up to two Standard calls each, so a cap of
  10 lowers the ceiling.
- **A new server's first month** is the most expensive stretch: the full
  10 writes most nights, plus the one-time judging of the backlog.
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
whether a person reading their own wiki would want a page here. How many
are written each night is the cap in section 3.

**Your choice wins.** A subject whose article you deleted, or whose
maintenance you set to `never`, is never nominated again. Deleting a first
article the maintainer wrote records that as a removal, so the same
subject is not written again next week.

The numbers in the table are starting points. Slice 5 measures how many
subjects each bar nominates on a server with real records, without
copying any of them into the repo, and sets the bars so a night's
nominees fit one judge call.

**Built in slice 5** (`night::nominees`), after measuring each bar on a
server with real records:

- The person, place and year bars stay as written. A place counts days
  with a visit ref (`data_location_visit`); no ref has the role
  `location`.
- An organization is nominated when its `relationship_type` is anything
  but `vendor`, which is the default every imported organization gets,
  or when it is a merchant in 3 distinct months. "Someone there you wrote
  to" is left out: nothing links a person to an organization yet.
- Objects and chapters get no nominee code. A thing gets its page when
  you name it and a chapter when you draw it, so both reach the night as
  revisions.
- A burst is about-links from at least 3 distinct sources in the last 7
  days, after fewer than 13 in the 90 days before (under one a week).
- Away from home is read from `home_place_id`'s coordinates: a named
  place more than 100 km away with a visit in the last 30 days, and a
  person who attended or was talked about on one of those days. Not
  organizations: a trip's shops and cafes would crowd the list.
- A subject the judge left (`app_subject_looks`, migration 0174) comes
  back when its count is at least double the one it was judged on, or
  when a burst or trip fires again and its last look is a week old.
  A nominee the judge picked records its look when a run hands it over,
  so a pick the cap had no room for is judged again.
- Until subject cleanup is built, the bars count raw rows: duplicates
  are not merged. Rows with no name are left out, and so are you: the
  person your profile points at and any person with your profile's name.
  A real server's first run queued the owner, whose profile pointed at no
  person while several rows carried their name.
- On the server measured, the first night fits in a few judge calls, and
  most nights after it add a handful of nominees. The cap stays 10, with
  3 for first articles.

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
   The skill stays as it is on each server. Built on wave 2026-12-08
   (migration 0169, which also moves the skill's visits, ⌘K picks and
   Inbox seen keys). Turning the skill on and `models: lite` wait for
   slice 4.
2. **One door creates.** `revise_article` creates a missing article
   through the create path; the subprocess hands over a FIRST WRITE for an
   entity with the `entity_article_gen` dossier. The write button runs the
   skill for that subject (decision 6). Built on wave 2026-12-08: the
   button keeps a request (`app_article_requests`, migration 0170) and
   starts the skill, a click while a run is going starts it again when
   that run ends, and the one-shot writer is deleted. The migration also
   turns the skill on (decision 1), moved here from slice 4 because a
   button that asks a skill needs the skill on (owner, 2026-12-08: "Turn
   the skill on now"). Until slice 4 the skill runs on its hourly schedule
   with today's due rule.
3. **Stories through the agent phase.** The project branch of
   `revise_article` (marks, `check_story`, `with_sources`), the story
   hand-over in the subprocess, the six eval runs through the agent phase.
   The tokio loop still runs. Built on wave 2026-12-08:
   `project_story::hand_over` and `revise_story`, the column
   `app_projects.story_marks` (migration 0172), the tool sending a project
   to `revise_story`, and a project request in `app_article_requests`
   handed over by the subprocess. Nothing makes a project request yet;
   the page's button still calls `write_now` until slice 4. Through the
   agent phase the six cases came out as expected 18 times in 18 (three
   runs), and through `ask_checked` 18 in 18, with one to three model
   calls a case (`score_the_agent_phase`, `score_the_model`).
4. **The judge and the queue.** Candidates from every kind, the Lite call,
   `judged_due_at`, the night schedule, and the cap. Delete `project_story::spawn` and `first_write`, `revise`,
   `ask_checked`. Privacy boundary and manual updated. Built on wave 2026-12-08:
   `api::wiki_maintainer::night` (candidates with a digest of what moved,
   the judge under `prompts/wiki/judge.md`, the cap, the queue). The queue
   is a table, `app_wiki_queue` (migration 0173), not a `judged_due_at`
   column on the article rows, because a project with no story has no
   article row. `due_articles` takes requests only; the 7- and 30-day rests
   are gone. The project brief is in the registry. The story button keeps a
   request and starts the skill (API 25), and the page asks for the story
   until the request is done. `spawn`, `pass`, `first_write`, `revise`,
   `ask_checked` and `write_now` are deleted. Not yet measured on a server
   with real records; slice 5's measurement covers it.
5. **First-article nominees.** The bars, the two salience triggers, the
   removal memory. Measure on a real server; set the bars and the cap.
   Built on wave 2026-12-08, as written at the end of section 4. Deleting
   an article records a removal and pressing Write clears it. A nominee's
   first article is handed over with the same dossier a Write button
   sends; a year's with its written-up days, and its `wiki_years` row is
   made on the way.

Slices 1 and 2 can ship alone. Slice 2 turns the skill on, so from it on
every server pays for the hourly revisions today's due rule allows: one
article an hour at most, an existing article only after its rest, and only
when its evidence moved. Slice 4 changes that rule for every kind, so it
waits for the measurement in slice 5's method run against slice 4's
candidates.

## Decisions

All answered by the owner on 2026-12-08:

1. **The skill is on by default, and the migration turns it on for every
   server.** Owner: "yes". No server can tell "off by choice" from "off
   as shipped", and a server with it off would lose its project stories.
   This replaces the rule in the header of `entity_article_gen.rs` that
   an entity gets an article only when someone asks for one ("the gate is
   consent"). That rule was written because automatic first drafts spent
   money with nothing in the UI saying so; the nightly cap and the
   skill's run log answer that now. The header is rewritten in slice 2,
   and slice 2's migration (0170) turns the skill on.
2. **10 writes a night, 3 of them kept for first articles.** Owner:
   "Maybe make 10 and 3?" How the slots fill, and what happens on a new
   server, is in section 3.
3. **No minimum rest between versions of one article.** Owner: "dont
   like this, rm". The judge and the writer decide when a busy subject
   has changed enough.
4. **The name people read is "the wiki maintainer".** Owner: "yes wiki
   maintainer". The UI copy (`EntityArticleSection.svelte`,
   `ThingPage.svelte`) and the manual's glossary change in the release
   that ships the rename. Add the word to `agents/build/ontology.md`
   first.
5. **The day page stays outside this skill.** Owner: "yes day page is a
   separate skill". "Every wiki article" here means every kind with a
   brief; the day has its own writer.
6. **The Write button asks the skill.** Owner, 2026-12-08: "Ask the
   skill". A person, place or organization page with no article has a button that writes one, and a project page has
   one that writes its story. Today each button calls a model directly
   inside the server, and the article appears a few seconds later
   (`write_entity_article_now`, `project_story::write_now`). Under this
   plan the skill becomes the only thing that writes articles. The two
   ways that were weighed:
   - **The button asks the skill** (chosen). Pressing it marks the article as
     requested and starts a skill run at once. The article appears in
     about a minute, written by the same writer with the same checks as
     every other article, and the page shows that it is being written.
   - **The button keeps its own writer.** The article appears in
     seconds, but a first article then has two writers with two prompts,
     and prompts that say one thing twice drift apart (the reason
     `agents/build/wiki-maintainer.md` gives for never paraphrasing a
     prompt).

   With the maintainer on, most pages will already have an article, so
   the button is pressed rarely, and one writer is worth a minute's wait.
