# Suggestions and insights plan

Status: **Proposed 2026-11-25. Slice 1 built on wave 2026-11-28, uncommitted and not run on a server.** Decisions are at the end: fourteen
settled, one open.

Your server links the records that come in to your threads. Each morning an
AI pass reads the threads that changed and does up to three things for each:
rewrites the thread's status, makes a **suggestion**, or raises an **insight**.
An insight that keeps coming back is written up as a **report**.

- A **suggestion** changes your data, and you answer with one tap: add this
  task, file this here, was this the lesson's address?
- An **insight** tells you something: a sentence with its evidence.
- A **status** is one to three sentences on where the thread stands.

Those are the words people see (owner, 2026-11-25: "Got it: suggestions &
insights"). `note` stays the code's word for an insight.

## The four jobs

| Job | Example | Clock |
|---|---|---|
| **Don't let me drop things** | An email from someone that you do care about, still unanswered. Something you said you would do and never wrote down. | Hours to days |
| **Keep the background running** | The car. Not a project, and not something you want in the sidebar all year. | Months |
| **Keep my threads complete** | The lesson on your calendar, the visit to its address and the payment to the teacher all land in *Spanish lessons* without you filing them. | Continuous |
| **Help me do a thread better** | "On Thursdays you keep the lesson and move the long run to Friday." | Weeks |

All four run on one mechanism: magnets link records to threads, new records
make a thread dirty, and a dirty thread gets a pass.

## Who it serves

- **Narrative seeker** (primary): each thread has a short status in words, kept
  current, and an insight is written with care.
- **Quantified self** (primary): an insight shows its numbers, and a report
  carries its figure and its SQL, rerun each night.
- **Tech prosumer**: a server that files and notices between visits.
- **Recovery**: nothing counts days or tallies you; a suggestion is a neutral
  choice.
- **Data sovereign**: linking is rules on your server with no model, and a
  thread's page lists the magnets that file into it.

## What exists today

- **Records.** Collectors and syncs write one row per observation into the
  `data_*` tables.
- **Records to entities.** `wiki_refs` links a record to a person, place or
  organization by rules (`entity_resolution/`).
- **Records to threads.** Only by hand (`app_thread_items`). The thread page has
  "Adding: Manual / Automatic" (`is_adding_automatic`), and nothing on the
  server acts on it. `app_threads` also has `dirty_at` and `centroid` columns
  that nothing in `api/threads.rs` reads.
- **Thread status.** `app_threads.current_status` and `current_status_at`
  exist, and you write the status yourself.
- **Listed and unlisted threads are gone** (inbox-list-plan, 2026-11-25:
  "I don't know what listed and unlisted are. Just remove."). The
  `is_listed` column stays and nothing reads it. Background threads, below,
  replace the idea with a clearer name.
- **Backlog.** `app_threads.is_backlog` keeps a parked thread out of the week
  view.
- **Insights.** `api/notes.rs`: two SQL rules, `clash` and `unplanned`, worked
  out on read, shown in the Inbox and at `/insight/{key}`.
- **Suggestions**, on separate paths: thread suggestions after setup
  (migration 0103), location questions, and home proposals (planned in
  threads-plan slice 5, not built).
- **Passed dates.** A task whose date has passed already sits under Today in
  the Inbox list (`whenOf` in `InboxList.svelte`).
- **The report skill.** `applets/insight-report/SKILL.md`: deep slot, $5, a tool
  loop, run only from "Write it up".
- **Schedules.** A skill can run on a cron with a dollar limit per run
  (`morning-examen`). Nothing runs one skill once per thread.

## Thread states

A thread is in one of four states (owner, 2026-11-25: "active, background,
triaged, archived").

| State | What it means | Morning pass |
|---|---|---|
| **Triage** | A thread your server suggested ("Keep track of the car?"), waiting for you to make it Active or Background, or say no. It sits in the Inbox's Triage section, where an unsorted task waits too. | None |
| **Active** | You are working on it. It is in the sidebar and the Inbox. | On a day it changed, otherwise twice a week |
| **Background** | Ongoing, and out of your way until something needs you: the car, the house. Not in the sidebar, and its tasks stay out of the Inbox's main list until one is due soon or the pass makes a suggestion. Found on the Threads page. | About once a month |
| **Archived** | Ended, finished or dropped (`archived_at`, `outcome`). | None |

- The word is **Background** (owner, 2026-11-25). "Ambient" was considered and
  set aside: it is less plain, and the app already uses it for always-on audio.
- It is a property on the thread page, Active or Background, which you set.
  Your server can offer one from a suggestion.
- Storage: one new column, `app_threads.is_background`. A Triage thread is an
  open row in `app_thread_suggestions`; it has no thread row until you accept
  it.
- The Threads page gets three tabs: Active, Background, Archived.
- Order still matters among active threads: dragging sets which come first.

## Magnets: which records belong to which thread

A thread has **magnets** (owner's word, 2026-11-25). A magnet is a saved rule
that names a field and a value. Every record that matches is in the thread. No
model runs, the answer is the same every time, and it can say why: "In this
thread because it is from Maya."

An earlier magnet filed by embedding similarity and was cut. This one is exact
rules only. Conversations are also filed by a model, beside magnets: the Lite call
that titles a conversation names the active threads it is about, files it
into those set to Adding: Automatic and suggests the rest
([sessions-plan.md](sessions-plan.md), decision 8). That is a reading of the
conversation, not a rule, so it never becomes a magnet by itself.

| Record | What a magnet can match |
|---|---|
| Calendar entry | a series by title, a calendar by name, an attendee, a place name |
| Email | a sender, a conversation, a label |
| Message | a sender, a conversation |
| Transcript | a person or place it resolved to |
| Visit | a place |
| Workout | a workout type |
| Transaction, purchase | a merchant, a merchant category |
| Browsing, app session | a domain, an app |
| Document, bookmark, photo | a tag, a source; otherwise filed by hand |
| Any record linked to an entity | the thread's person, place, org or thing, through `wiki_refs` |

How a magnet comes to exist:

1. **You file something by hand**, and your server offers the rule behind it:
   "File everything from Maya into Spanish lessons?"
2. **The morning pass suggests one** when it sees unfiled records that fit the
   thread. The model proposes a rule; it never writes a link.
3. **A thread made from a suggestion** starts with the magnets that suggested
   it.

Rules for the layer:

- A record can be in more than one thread, or in none.
- Membership by magnet is worked out by query, so removing a magnet removes
  what it brought in and nothing else. `app_thread_items` stays for what you
  filed by hand.
- "Adding: Automatic" becomes real: on, magnets file silently; off, each match
  is a suggestion.
- The thread page lists its magnets, and you can delete any of them.
- Storage: `app_thread_magnets` (thread, field, value, who added it).

The car is the example for the background job. "Car" is a background thread with
magnets for the garage's emails, visits to the garage, and payments in that
merchant category. Nothing else is needed to keep track of it: the records
gather on their own, and a pass looks at them every so often.

## Dirt: when a thread gets a pass

A thread gets dirty when something new touches it: a record a magnet brought
in, a task added or finished, a page edited, a brief changed. The idea is the
one behind wiki notes, where enough new notes on an article lead to a rewrite.

| Thread | Gets a pass when |
|---|---|
| Active | It is dirty at all since its last pass, checked each morning. At least once a week regardless, since evidence can sit in records no magnet catches. |
| Background | Enough dirt has gathered, or about a month has gone by. A car due for service produces no new records, so time alone has to trigger a look. |

Dirt is counted by SQL from the last pass's time. A thread that is not due
costs nothing that morning.

## The morning pass

One run per thread that is due, on the standard slot, anchored on that thread
and free to read across the rest of the record.

1. **SQL builds a pack first**, at no model cost:
   - the thread's brief, status, tasks and magnets;
   - what is new since the last pass, including things worth a look that rules
     found: mail in the thread with no reply from you, a task whose date
     passed, calendar entries that overlap another thread's;
   - open suggestions and insights, and what you dismissed.
2. **The model reads across** with the chat agent's query tools.
3. **It calls up to three write tools**, or none:
   - `set_status(sentences)`: one to three sentences on where the thread
     stands. Allowed only when enough has changed since the status was last
     written; otherwise the old status stays.
   - `suggest(kind, about, sentence, evidence)`
   - `raise_insight(kind, about, sentence, evidence, until or query)`
4. **Nothing is the expected result** on most days.

Rules never speak to you directly. An unanswered email or a passed date is a
candidate in the pack, and the model decides whether it is worth a
suggestion. That is how "I don't care about most emails, but sometimes I do"
is handled: the rule finds every candidate for free, and the judgment is the
model's, made with the thread in front of it.

For a background thread the same pass is the upkeep. It reads what gathered,
updates the status ("Last serviced in May at the garage on Fifth"), and
suggests a task only if something needs doing.

## Offer

**Two tables**: `app_suggestions` and `app_insights`. The two rule insights
keep being worked out on read. Thread suggestions and home proposals move onto
`app_suggestions`.

**A key on every item**, built by the server from its kind and what it is
about (`reply:<conversation>`, `magnet:<thread>:<field>:<value>`,
`clash:<a>:<b>`). The key makes a repeat recognizable, keeps a dismissed item
dismissed, gives one owner to something two threads both find, and counts the
days an insight comes back.

**Kinds are a fixed list in code.** Suggestions: task, reply, file, magnet,
thread, where, archive. Insights: clash, unplanned, prep, week, pattern.

**The gate.** Every suggestion passes these checks in code before it shows:

1. It names its source: the email, the transcript line, the records.
2. It has a window, arrives inside it, and leaves after it.
3. It is new: no open task like it, not dismissed, and not already dealt with
   where that can be checked.
4. The next step is yours.
5. One tap accepts it.
6. A daily limit holds the rest back, nearest window first.

**Where it shows.** The Inbox's Triage section, which replaced the "Virtues"
section on 2026-11-26 (commit 509fdbb9d). A thread's page shows its
status at the top and its own suggestions and insights. `Inbox / Insights`
lists every insight (on the design canvas as "Explore: the Insights listing").

## Reports

- **A pattern insight that comes back on three separate days becomes a
  report.** So does one you ask for ("Write it up").
- **At most $0.10** (owner, 2026-11-25): the pass saved the query behind the
  pattern; its result and the records cited form a small evidence pack; one
  call on the standard slot writes the prose, with no tool loop. The figure is
  drawn from the saved query.
- **Every night, SQL reruns each report's query.** If the counts no longer
  support it, it is marked "Stopped holding" with the date. If they changed
  and still hold, it is written again.
- A report you edited is kept; a rewrite becomes a version. One that cites a
  deleted record (`api::deletions`) is re-checked that night.
- A pattern needs a minimum number of events (about eight), and the abstract
  states the sample.
- The page is the v7 layout on the design canvas, without the rating footer.
  Pages needs: no sheet, thread chips in the masthead, no byline, the serif
  Abstract heading with a full-width rule, indented table sub-rows, a weekly
  dot-grid chart mark, and one new block (the action button) that waits for
  `document-contract-plan.md`.
- Skill changes (`applets/insight-report/SKILL.md`): standard slot, $0.10,
  sections Abstract, Methods, Findings, Limits, Records cited, plain headings,
  footnotes to records, no bold sentence.

## Cadence and cost

Settled 2026-11-25, owner: "$2 to $5 a month with it running once a day in the
morning for active threads only."

| Work | How | Cost |
|---|---|---|
| Linking, dirt, the pack, the nightly re-check | SQL | None |
| A pass on an active thread | Standard slot, stop at 8 steps or $0.05 | $0.01 to $0.03 |
| A pass on a background thread | The same, about monthly | $0.01 to $0.03 |
| A report | Standard slot, one call | At most $0.10 |

At ten active threads and twenty background ones that is about $2 to $5 a month.
Each pass's cost is logged, and the real figure is read off a real box in the
week it runs there before release.

## Hard problems

- **Something said aloud, the same day.** "I should do laundry this afternoon"
  is gone by tomorrow's pass. Catching it needs a look as transcripts arrive,
  riding on a model call that already reads them, and speaker attribution is
  parked, so your server cannot be sure who said it. Left for after the pass
  works (slice 6).
- **Mail in no thread.** An email you care about from a sender no magnet
  catches reaches no pass. One extra run each morning over what is in no
  thread would cover it (slice 3).
- **Things.** `wiki_refs` links people, places and organizations. A car is
  reached through merchants and titles, by magnets, not by an entity link.
- **Who makes a background thread.** The first one has to be suggested from
  records in no thread ("Keep track of the car?"), which also needs the run
  over what is in no thread.
- **One run per thread.** The applet runner starts one run with one budget. It
  needs a run per thread, each with its own limit and a stop on steps.
- **Nothing pushes.** APNs sends nothing today (`reminders-plan.md`).
- **How a passed date looks on a task.** A quiet mark: the date in a muted
  color, no red, no "past due" label (decision 9). It keeps to the rule
  against overdue alarms.
- **Sensitive threads** were removed (owner, 2026-11-30): suggestions are one list, with no group kept closed.

## Slices

The pass comes first, small, so there is something to judge before the linking
under it is built (decision 7).

### Slice 1. The small morning pass

**Built on wave 2026-11-28, uncommitted, not yet run against a model or a
real server.** The schema for the status author, `is_suggesting`,
`last_looked_at` and Background came with threads-plan slice 8 (migration
0113); this slice added the rest.

How it runs:

1. **`crate::thread_pass`** checks every 15 minutes. From 6 AM in your zone,
   each active thread with suggestions on that was not looked at today is due
   when a task, a chat, a page or anything filed in it changed since its last
   look, or when it has not been looked at for three days. The thread row's
   own `updated_at` does not count, because the pass writes to that row.
2. **SQL builds the pack**: the description, the status and who wrote it, open
   tasks, tasks done since the last look, what is filed in the thread, chats
   in it since the last look, records tied through `wiki_refs` to the people,
   places and organizations filed in it, and what was already suggested. Each
   record has a handle (`f2`, `c1`, `e3`).
3. **One headless run per due thread** (`agent::headless`, as
   `crate::task_runner` does for requests), on the standard slot, with no
   chat, the tools `think`, `sql_query`, `semantic_search`,
   `set_thread_status` and `make_suggestion`, a $0.05 ceiling per run and a
   $0.20 ceiling across a rolling day. The prompt lives in
   `thread_pass.rs`, like the request runner's; there is no skill file and no
   change to the applet runner.
4. **The two tools** (`tools/thread_pass.rs`) work only inside a pass over
   their own thread. Evidence is a pack handle or a record as
   `<kind>/<id>`; the server writes each evidence line from the real row.

What it stores and shows:

- **`app_suggestions`** (migration 0116): kinds `task`, `file` and `archive`,
  the server-built key (unique across every status), evidence that may not be
  empty, a payload, and an optional `until`.
- **The gate** (`api::suggestions::propose`, owner, 2026-11-25: "Add keys and
  gate to the plan so it doesnt repeat"): refuses a repeat of anything
  accepted or set aside, a second suggestion for a thread on the same day, an
  open task with the same title, a record already in the thread, a closed
  thread, and a thread or owner with suggestions off.
- **The status**: `set_thread_status` writes one to three sentences with
  `current_status_by = 'server'` and its refs, and never replaces a status
  the owner wrote (owner: "Save who wrote it"). The thread page does not show
  the status today; where it shows is open in threads-plan.
- **Settings, Assistant**: "Suggestions and insights", one switch
  (`app_assistant_profile.is_suggesting`). Each thread's switch is in its ⋯
  menu (threads-plan slice 8).
- **The Inbox**: each open suggestion is a row in Triage with its thread's
  name, and the right side shows what it rests on, the accept button in the
  words of what it does ("Add the task", "File it in the thread", "Archive the
  thread") and Not now (`ChangeDetail.svelte`, `stores/suggestions`). Routes:
  `GET /api/suggestions`, `POST /api/suggestions/:id/accept` and
  `/dismiss`.

Not done in this slice:

- **The 8-step stop.** Only the $0.05 ceiling applies. `HeadlessJob` takes no
  tool caps, and `agent/headless.rs` had another session's uncommitted edits
  when this was built.
- **A run against a model and a week on a real server.** Tested with unit
  tests only: the gate, the due rule, the owner's status kept, the pack.
- Magnets, dirt counting, background threads, insights and reports.

### After it

Each is added when the pass shows it is needed, and attaches where the table
says.

| | Slice | Attaches at |
|---|---|---|
| 2 | **Magnets.** `app_thread_magnets`, proposed from a thread's brief and from what the pass keeps citing; "Adding: Automatic" returns. | The SQL that gathers the thread |
| 3 | **Dirt counting and background threads.** The car, on a slower schedule; the run over what is in no thread, which suggests new background threads. | The last looked time and the schedule |
| 4 | **Insights.** `raise_insight` and `app_insights`. | A third tool |
| 5 | **Reports** at $0.10, the three-day rule, the nightly re-check, the Pages changes, the Insights page. | The insight's saved query |
| 6 | **Same-day loose ends.** | Sized later |

Then one week on a real box before release.

## Decisions

All settled decisions are the owner's, 2026-11-25.

1. **Settled: the words are suggestion and insight.** A report is an insight
   written up.
2. **Settled: once a day in the morning, $2 to $5 a month**, a stop at 8 steps
   or $0.05 a pass, weekly as the fallback.
3. **Settled: reports**, at most $0.10, on the standard slot.
4. **Settled: two tables, one run per thread, SQL builds the pack first.**
5. **Settled: the linking rules are called magnets.**
6. **Settled: no standalone rule suggestions.** Rules feed the pack and the
   model decides what is worth saying. No suggestion for a passed date.
7. **Settled: the first slice is the small morning pass**, with keys and the
   gate, who wrote the status, and the last looked time in it. This replaces
   the earlier "suggestions first" order: magnets follow the pass.
8. **Settled: upkeep is a low-tier thread with magnets that a pass looks at
   every so often**, with no interval machinery. The pass keeps each thread's
   status, one to three sentences, rewritten only when enough has changed.
   Ratings are removed for now.
9. **Settled: a passed date gets a quiet mark on the task** ("Quiet mark, no
   red"): the date in a muted color, no "past due" label.
10. **Settled: "Adding: Manual / Automatic" is hidden until magnets exist.**
11. **Open: Inbox only**, with no sidebar door? Recommended.
12. **Settled: one "Suggestions and insights: On / Off" property per thread**,
    on by default for active threads ("Yes, on by default"), plus one switch
    in Settings.
13. **Settled: the skip rule for slice 1** ("Yes, use it"): a pass on a day
    when the thread changed, otherwise twice a week.
14. **Settled: four thread states, Triage, Active, Background, Archived**
    ("active, background, triaged, archived"). The word is Background.
    Listed and unlisted stay removed.
15. **Settled 2026-11-27: Backlog folds into Background** (threads-plan,
    migration 0113).
