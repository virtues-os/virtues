# Suggestions and insights plan

Status: **Proposed 2026-11-25. Slice 1, the small morning pass, was built and
then removed on 2026-12-02. Suggestions stay. Slices 2 to 6 are not built.**
Decisions are at the end: fourteen settled, one open.

The owner removed the pass on 2026-12-02 ("Yes, remove it"). It ran only for
tracked projects, what tracking shows is not decided, and little is filed
into a project for a pass to read. The skill, its two write tools, the
`each: thread` run mode and the development route that ran one pass are
gone. A pass comes back once records reach projects and the shapes of a goal
are decided ([threads-plan.md](threads-plan.md#the-model-from-2026-12-01)),
and the decisions below on cadence and cost apply to it then. Until then,
nothing reads a project's Virtues Tracking switch.

On 2026-12-01 the owner replaced threads with projects and made Virtues
Tracking a choice on each project: with tracking on, a project gets progress
and insights, and with it off it gets neither. Read "thread" as "project"
here.

The design below: each morning an AI pass reads the threads that changed and
may rewrite a thread's status or make one suggestion. Raising an insight is
planned.

- A **suggestion** changes your data, and you answer with one tap.
- An **insight** tells you something: a sentence with its evidence. One that
  keeps coming back is written up as a **report**.
- A **status** is one to three sentences on where the thread stands.

Those are the words people see (owner, 2026-11-25: "Got it: suggestions &
insights"). `note` stays the code's word for an insight.

## The four jobs

1. **Don't let me drop things:** an unanswered email you do care about, or
   something you said you would do. Slice 1.
2. **Keep the background running:** the car, which you do not want in the
   sidebar all year. Background threads left the app on 2026-11-28, and the
   2026-12-01 model gives a pass only to tracked projects, so where upkeep
   lives is not decided.
3. **Keep my threads complete:** the lesson, the visit to its address and the
   payment all land in "Spanish lessons". Slice 2.
4. **Help me do a thread better:** "On Thursdays you keep the lesson and move
   the long run to Friday." Slices 4 and 5.

What each persona gets: the narrative seeker, a status in words on each
thread; the quantified self, insights with their numbers and reports with
their figure and SQL; the tech prosumer, a server that files and notices
between visits; recovery, nothing that counts days, and a passed date shown
muted; the data sovereign, magnets listed on the thread's page.

## What the code has

- **The pass is not in the code.** It was `skills/thread-pass/SKILL.md` with
  a SQL gate, one run per due thread, the standard slot and a limit of $0.05
  a run; git history has it.
- **Suggestions** are `app_suggestions` (migration 0116): kinds `task`,
  `file`, `archive`. The gate is `api::suggestions::propose` (owner,
  2026-11-25: "Add keys and gate to the plan so it doesnt repeat"). It
  refuses a suggestion with no evidence, a key used before in any status, a
  second one for a thread that day, a task you already have, a record
  already filed, a closed thread, and suggestions switched off. The server
  builds the key. Added later: a suggestion with no thread (migration 0139),
  and withdrawal when life settles one (migration 0143).
- **The status:** a project keeps `current_status` and who wrote it (owner:
  "Save who wrote it"). Nothing on the server writes one now. Only the
  Projects page's list shows it.
- **Switches:** `is_suggesting` on `app_assistant_profile` (Settings) gates
  every suggestion. `app_projects.is_tracking` is the project's switch, and
  nothing reads it. `app_projects.last_looked_at` was the pass's and nothing
  writes it.
  TODO(2026-12-02): drop `last_looked_at` in the next projects migration.
- **Where a suggestion shows:** an Inbox row (`inbox/ChangeDetail.svelte`)
  and its thread's page (`ThreadList`). Routes are under `/api/suggestions`.
- **Insights today** are two SQL rules in `api/notes.rs`, `clash` and
  `unplanned`, worked out on read and shown at `/insight/{key}`.
- **Suggested threads** (`api/thread_suggestions.rs`) come from the setup
  pass and from story arcs. One has no thread row until you accept it; this
  page called that state Triage.
- **Filing by a model.** The Lite call that titles a conversation files it
  into the active threads it is about that are set to Adding: Automatic
  (`threads::file_by_model`) and suggests the rest
  ([sessions-plan.md](sessions-plan.md), decision 8). The web app has no
  control for Adding.
- `app_threads.dirty_at` and `centroid` exist and nothing reads them.
  `skills/insight-report/SKILL.md` runs on the deep slot at $5 a run.

## Magnets (slice 2, not built)

Since 2026-12-02 the word people see is **Smart folder**, and it is one
switch on a project that is on or off, with no setting that asks first. It
works from a description of the project that your server writes
([threads-plan.md](threads-plan.md#what-was-decided)). The saved rules
below were written before that, and whether any of them survive beside the
description is not decided.

A thread has **magnets** (owner's word, 2026-11-25). A magnet is a saved rule
naming a field and a value, and every record that matches is in the thread.
No model runs, and it can say why: "In this thread because it is from Maya."
An earlier magnet filed by embedding similarity and was cut. The model's
filing of conversations stands beside magnets and never becomes one.

| Record | What a magnet can match |
|---|---|
| Calendar entry | a series by title, a calendar by name, an attendee, a place name |
| Email, message | a sender, a conversation, a label |
| Transcript | a person or place it resolved to |
| Visit, workout | a place, a workout type |
| Transaction, purchase | a merchant, a merchant category |
| Browsing, app session | a domain, an app |
| Document, bookmark, photo | a tag, a source |
| Any record with a ref | the thread's person, place or organization (`wiki_refs`) |

- **How one comes to exist.** You file something by hand and your server
  offers the rule behind it. Or the pass proposes one from unfiled records
  that fit; the model never writes a link. A thread made from a suggestion
  starts with the magnets that suggested it.
- **Membership is a query** over `app_thread_magnets` (thread, field, value,
  who added it), so removing a magnet removes only what it brought in.
  `app_thread_items` stays for what you filed by hand.
- **Adding: Automatic** files matches silently; Manual makes each match a
  suggestion. The thread page lists its magnets, and you can delete any.
- `wiki_refs` has no objects, so a car is reached by merchants and titles.

## The other slices

- **3. Dirt counting, upkeep, and what is in no thread.** SQL counts what
  changed since the last look. An upkeep thread gets a pass when enough
  gathers or about monthly, since a car due for service makes no new
  records. One extra run each morning over records in no thread covers mail
  no magnet catches and suggests new threads ("Keep track of the car?").
- **4. Insights.** A third tool, `raise_insight(kind, about, sentence,
  evidence, until or query)`, and `app_insights`. Kinds: clash, unplanned,
  prep, week, pattern. The two rule insights stay worked out on read.
- **5. Reports.** A pattern insight that comes back on three separate days
  becomes a report, as does one you ask for. At most $0.10 (owner,
  2026-11-25): the pass saved the query behind the pattern, and one call on
  the standard slot writes the prose from its result, with no tool loop.
  Every night SQL reruns each report's query: one that no longer holds is
  marked "Stopped holding" with the date, and one that changed is written
  again. A report you edited is kept and a rewrite becomes a version. A
  pattern needs about eight events, and the abstract states the sample.
  Its action button waits for
  [document-contract-plan.md](document-contract-plan.md).
- **6. Same-day loose ends.** `skills/spoken-requests` now catches an
  explicit request said aloud as transcripts arrive. "I should do laundry
  this afternoon" is still missed, and speaker attribution is parked.

Suggestion kinds planned and not built: reply, magnet, thread, where.

## Cost and rules

Owner, 2026-11-25: "$2 to $5 a month with it running once a day in the
morning for active threads only." A pass costs $0.01 to $0.03 and a report at
most $0.10; linking, the pack and the nightly re-check are SQL. Read the real
figure off a real server in the week the pass runs there, before release.

- **Rules never speak to you directly.** An unanswered email or a passed
  date is a candidate in the pack, and the model decides whether to suggest
  ("I don't care about most emails, but sometimes I do"). Most mornings the
  right result is nothing.
- **Nothing pushes.** APNs sends nothing ([reminders-plan.md](reminders-plan.md)).
- **Sensitive threads** were removed (owner, 2026-11-30): suggestions are one
  list, with no group kept closed.
- **Listed and unlisted threads are gone** (2026-11-25: "I don't know what
  listed and unlisted are. Just remove.").

## Decisions

All settled decisions are the owner's, 2026-11-25, unless dated.

1. **Settled: the words are suggestion and insight.** A report is an insight
   written up.
2. **Settled: once a day in the morning, $2 to $5 a month**, a stop at 8 steps
   or $0.05 a pass, weekly as the fallback.
3. **Settled: reports**, at most $0.10, on the standard slot.
4. **Settled: two tables, one run per thread, SQL builds the pack first.**
5. **Settled: the linking rules are called magnets.**
6. **Settled: no standalone rule suggestions.** No suggestion for a passed
   date.
7. **Settled: the first slice is the small morning pass.** Magnets follow.
8. **Settled: upkeep is a low-tier thread with magnets that a pass looks at
   every so often**, with no interval machinery. Ratings are removed.
9. **Settled: a passed date gets a quiet mark on the task** ("Quiet mark, no
   red"): the date in a muted color, no "past due" label.
10. **Settled: "Adding: Manual / Automatic" is hidden until magnets exist.**
11. **Open: Inbox only**, with no sidebar door? Recommended.
    [inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md) (2026-11-30)
    put insights on their thread and added no door.
12. **Settled: one "Suggestions and insights: On / Off" property per thread**,
    on by default for active threads ("Yes, on by default"), plus one switch
    in Settings. Virtues Tracking replaces the per-thread switch.
13. **Settled: the skip rule for slice 1** ("Yes, use it"): a pass on a day
    when the thread changed, otherwise twice a week. The gate uses three
    days.
14. **Settled: four thread states, Triage, Active, Background, Archived**
    ("active, background, triaged, archived"). Replaced on 2026-12-01 by
    Backlog, Active, Finished and Archived.
15. **Settled 2026-11-27: Backlog folds into Background** (threads-plan,
    migration 0113).
