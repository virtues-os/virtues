# Helping someone give a project a goal

Status: **proposed 2026-12-02 and revised the same day, after the owner's
second round of decisions reversed several from the first. Nothing on this
page is built, and the dialog has to be redrawn.** It covers when a goal can
be tracked, examples, what is settled about the New project dialog, and the
prompt for the help. The model this rests on is in
[threads-plan.md](threads-plan.md#the-model-from-2026-12-01) and the words
are in the [ontology](../build/ontology.md). The boards are on the Claude
Design canvas "Project page with tracking" (private to the owner). They
were drawn before the second round and still show one switch, an end date
that is required and an "Add to Backlog" button. Every example here is
invented.

Delete this plan when the help ships. What survives is the prompt in its
skill folder and a manual page.

## What the owner decided on 2026-12-02

The second round, which replaces what disagrees with it:

- **A project is a folder and needs only a name.** A goal is optional, and
  so is its end date. A goal is needed for one thing, Virtues Tracking.
- **Virtues Tracking and Smart folder are two switches.** Smart folder is
  the new word for Magnet. It is on or off: on, your server adds the
  records and conversations that fit; off, it adds nothing and suggests
  nothing. Virtues Tracking shows progress toward the goal and needs one.
- **A project has no state and no status.** There is no Backlog, so the
  dialog has no "Add to Backlog" button and no project "starts Active".
- **A general interest is a project with no goal.** The folder in Pinned
  from the first round is not needed.
- **Smart folder works from the project's description, which is written
  once and then belongs to the person.** Your server drafts a few lines
  from the name, the main link and the goal when the project is made or
  Smart folder is turned on. After that it never rewrites them. When the
  goal or the main link changes, it suggests an update in the Inbox. The
  description shows on the page under the word Description, where the
  person can edit it, and a chat in the project is given it with the goal.
  An earlier answer had your server rewrite it each night; the owner was
  not sure of that and chose this instead.
- **Smart folder's first sync asks how far back and how close.** How far
  back: from today, the last 3 months, the last year, or all time. How
  close: only close matches, or anything related. Your server proposes
  both from the goal and from when matching records start, the sample
  changes as either does, and one line says roughly how many records would
  come in, such as "About 140 records, from October on".
  On 2026-12-03 he replaced how close with examples: your server shows
  the records it would add and the ones it is not sure of, and the person
  moves one or types a correction
  ([project-page-plan.md](project-page-plan.md#open)).
- **A goal is enough direction for Smart folder to start.** For a project
  with only a name, your server shows the description it drafted and a
  sample of what fits, and adds nothing until the person accepts the
  description or fixes it.
- **Both switches are off for a new project and turn on by themselves when
  it is given a goal.** Turning tracking on turns Smart folder on, because
  tracking cannot run while Smart folder is off.
- **A project the person is done with is archived,** and nothing shows a
  state.
- **A project is created in a full dialog that builds it.** The owner
  ruled out a short dialog and chose the full one over making "Untitled
  project" at once for the person to name. Only the name is required. The
  goal, the description, the two switches and the links are in the same
  dialog, with what your server will do shown beside them.

Decided on 2026-12-03:

- **Virtues Tracking counts by a rule.** The owner: "virtues tracking needs
  a more specific and refined set of records that largely even could be
  deterministic through SQL queries". Your server proposes what counts once,
  from the goal, and after that the count is a query, with no model call
  for each record. The rule's form is not designed.
- **Counts first.** The first version counts things the person does:
  sessions, events and tasks. A reading such as a weight or a bedtime, and
  a sum of money, come later. The shape's `kind: "reading"` waits with
  them.
- **Smart folder stops being a switch the person sees.** The gathered
  records become the sources of the project's story
  ([project-story-plan.md](project-story-plan.md)), so the lines above
  about two switches describe what is built today and will change.

The web already draws from a shape (`apps/web/src/lib/projects/shape.ts`,
`ShapeChart.svelte`). The only shape that exists is a project's tasks.

From the first round, still standing:

- **The help never advises against tracking.** The owner: "dont suggest
  against trakcing ever".
- **Your server reads the shape from the goal** and shows an example chart
  so the person can see what they are setting up.
- **The help runs when the person pauses typing,** about a second after
  they stop, on the Lite slot.
- **The help may be given the person's records.** The owner: "everything
  and anything can go to the model if needed". A search in code finds the
  records that match the project, and the model is given what it needs of
  them.
- **Your server looks back once** over earlier records. In the first round
  this happened when tracking turned on. It now belongs to Smart folder,
  which is the switch that adds records.

No longer true: an Active project needs a goal with an end date, tracking
is the one switch, tracking starts on for every project, a project leaves
Backlog when the person presses Start, and a project has no description.

## What the person sees

Settled:

1. Only the name is required, and one button makes the project.
2. The goal is one optional field. When it has what tracking needs, the
   shape appears under it, and the person can change any part.
3. An example of the chart this shape draws is shown in gray, with its
   label.
4. One line says what your server will count for this goal.
5. There are two switches, Smart folder and Virtues Tracking. Both are off
   until the project has a goal, and then both are on. Virtues Tracking
   with no goal says what it needs.
6. The description is on the project's page under the word Description.
   Your server writes it and the person can edit it. Before Smart folder
   adds anything to a project with only a name, the person sees the
   drafted description beside a sample of what fits.
7. Links are last. The main link comes first, in darker text with a small
   dot, and the others are gray. No link takes the accent color.
8. When the name matches a subject the person has a page for, a line
   offers to link the project to it.

The dialog's layout is drawn and described in
[project-page-plan.md](project-page-plan.md#the-new-project-dialog). The
shape is shown as the goal read back in a sentence with parts you can tap,
with no pills. That is the designer's choice and not yet confirmed.

## The wording

| Where | Words | Status |
|---|---|---|
| Empty Goal field | "What do you want done, and by when?" | approved in the first round; the date is now optional |
| Label above the example chart | "Example of your chart" | approved |
| Line about what is counted | "Counted from calendar events named Morning reading, or when you check off the task." The names change with the goal. | form approved |
| Line when the name matches a subject | "You have a page for Lakeside Design Conference." with "Link to it" and "Not now" | approved |
| The button | "Create project" | draft |
| Heading over the description | "Description" | the owner's choice |
| Smart folder, on | "Your server adds the records, chats, messages and transcripts that fit this project." | draft, split from the one-switch line the owner approved |
| Virtues Tracking, on | "Your server shows your progress toward the goal." | draft, split from the same line |
| Virtues Tracking, with no goal | "Needs a goal" | draft |

Removed with Backlog and the required date: "Give it a goal and an end
date, or add it to Backlog.", the "Add to Backlog" button, and "A project
needs something to get done and a date."

## When a goal can be tracked

A project never has to be ready. A goal can be tracked when it has the
first two parts of a shape. The third is optional.

| Part | The question it answers | Example |
|---|---|---|
| What is counted | What gets done, or what is measured? | reading sessions, dollars spent, tasks done, the time you fall asleep |
| The line | At least, at most, or between? | at least 3, under $300, by 11 PM, between 7 and 9 hours |
| The end, optional | By when, each period, or both? | by March 3; each week; each week until May 15 |

A goal missing the first or second part gets one question about that part.
A goal with no end is tracked by its current period and its recent ones,
and nothing adds up across them.

## Examples

All invented.

| What was typed | What it is | What your server does |
|---|---|---|
| "Conference talk". Goal: "Give the talk on March 3 with every step done." | Can be tracked. Tasks done, all of them, by a date. | Shows the shape and a chart that rises toward March 3. |
| "Morning reading". Goal: "Read for 30 minutes on Mon, Wed and Fri until May 15." | Can be tracked. Sessions, at least 3, each week, until a date. | Shows each week of the term. Says it counts calendar events with that name or the task being checked off. |
| "Eating out". Goal: "Spend under $300 a month eating out." | Can be tracked. Dollars, at most 300, each month, with no end. | Shows this month and the recent ones against the line. Never shows a pass or a fail for a single day. |
| "Sleep". Goal: "Be asleep by 11 on weeknights until March 7." | Can be tracked. A time of day, at most 11 PM, each day, until a date. | Shows a dot for each night against the line. Offers to count lights out as well, since that is the part the person does. |
| "Weight". Goal: "Reach 180 lb by June 1." | Can be tracked. A reading, at most 180, by a date. | Shows readings as a trend toward the date. Offers to count an action beside it. |
| "Guitar". Goal: "Play most evenings." | Can be tracked once "most" is a number. Evenings played, each week, with no end. | Asks which number "most" means, then shows this week and the recent ones. |
| "No drinks on weeknights until April 30." | Can be tracked. A total, at most 0, each week, until a date. | Shows a count for each week. Never shows days since. |
| "Learn Spanish". Goal: "Be fluent." | A project whose goal cannot be tracked yet. Nothing is counted. | Asks one question: "What would you do each week?" The project is made either way. |
| "Get healthier". No goal. | A project with no goal. | Asks nothing. Virtues Tracking is off and says it needs a goal. |
| "Model trains". No goal. | A project with no goal, for an interest. | Asks nothing. Smart folder can gather what fits. |
| "Lakeside conference work". No goal. | A project whose name matches an organization the person has a page for. | Offers to link the project to that page. |
| "Renew passport". | One step. | Says this looks like a single task and offers to add it as a task. |

## Rules for the help

- It proposes and the person decides. It never writes or rewrites the
  goal. The sentence stays the person's.
- It never asks for a goal. It speaks only once the person has typed one.
- It asks one question at a time, and only for the missing part.
- It says what it will count. When it can count nothing, it says so before
  tracking is turned on.
- It never advises against tracking.
- It may offer a different way to count the same goal: an action beside a
  result the person does not control, or a range where falling short and
  going over both matter. It offers one of these at most.
- It never names a value for the person, never calls a goal good or bad,
  and never predicts whether they will keep it.
- It never mentions streaks, days in a row or days since, and it never
  uses "missed", "failed" or "overdue".
- A name that matches a subject is found by code (`GET /api/subjects/match`),
  from names and aliases. The model is told about the match. It does not
  guess that a name is a subject.
- Every line follows the copy rules in CLAUDE.md: second person, sentence
  case, under about 25 words, no em dashes.

## The prompt, as a draft

The model returns data, and the app draws the shape, the chart and the
lines from it. The server checks the date, the line and the period before
anything is shown.

```text
You help someone set up a project in Virtues. A project is a folder for
something in their life. It may have a goal, and it does not need one. You
read what they have typed and, when there is a goal, say what shape it has.
You do not write the goal for them and you do not ask for one.

You are given: the project's name, its goal (possibly empty), today's date,
the names of subjects the name matched (possibly none), and the person's
records that a search found for this project (possibly none), each with its
kind, title and day.

A goal has a shape with three parts.
- counted: what gets done or measured. It is a total when it adds up
  (times, minutes, dollars, tasks). It is a reading when it is a level or a
  time of day (a weight, a balance, a bedtime).
- line: at least, at most, or between two values.
- end: optional. A date, a day, week or month the goal is judged in, both,
  or neither.

Decide what the entry is.
- project: a folder for something in their life, with or without a goal.
- subject: the name is a person, place, organization or object they have a
  page for, and no goal says what to do.
- task: it is one step.

Then fill in what you can.
- If there is no goal, return no shape and no question.
- If the goal says what is counted and where the line is, return the
  shape, with the end if the goal gives one.
- If one of those two parts is missing, return the part you found and one
  question about the missing part. Ask about one part only. Never ask for
  an end date.

Say what will be counted. From the records given, list the ones that would
show this goal being met, by kind and title. If none would, return an
empty list.

You may offer one other way to count the same goal, in one line, when one
of these is true.
- The goal is a result the person does not control directly, such as a
  weight or the time they fall asleep. Offer to count the action as well.
- The goal is a single number where falling short and going over both
  matter. Offer a range.
Never suggest turning tracking off, and never say a goal should not be
tracked.

Rules for every line you write.
- Speak to the person as "you". Use plain sentences under 25 words.
- Do not praise, judge or predict. Do not name a value they hold.
- Do not use the words streak, missed, failed or overdue, and do not count
  days in a row or days since.
- Do not restate their goal in your own words as a replacement.

Return only this JSON.
{
  "is": "project" | "subject" | "task",
  "shape": {
    "counted": string,
    "kind": "total" | "reading",
    "line": { "at": "least" | "most" | "between", "value": number | string, "upper": number | string | null },
    "each": "day" | "week" | "month" | null,
    "until": "YYYY-MM-DD" | null
  } | null,
  "missing": "counted" | "line" | null,
  "question": string | null,
  "counts_from": string[],
  "offer": string | null
}
```

## Open

1. Settled 2026-12-02: the person's words win, because your server never
   rewrites a description after drafting it.
2. Settled 2026-12-02 and changed 2026-12-03: the first sync asks how far
   back and says roughly how many records would come in. Examples the
   person corrects took the place of how close. There is no threshold to
   set.
3. Whether the dialog and the project's page share one component for
   their fields, so the two do not drift apart. The layout of both is in
   [project-page-plan.md](project-page-plan.md).
4. What one use of the help costs. It runs several times while someone
   types, so it has to be measured before it ships.
5. The lines marked draft in the wording table.
6. What happens to a record Smart folder adds wrongly: the person removes
   it and it stays removed, and whether a chart that counted it then says
   anything.

## What each persona gets

- **Narrative seeker:** a project is made with a name and nothing else. A
  goal stays a sentence in their own words, and the help is one question
  or one line.
- **Quantified self:** they see the shape and an example chart before
  tracking is on, learn what will be counted, and with Smart folder on get
  a project that is not empty on the first day.
- **Tech prosumer:** a field that understands a typed goal is worth showing
  someone. Its polish is not judged yet.
- **Recovery:** nothing asks for a goal or a date, and both switches are
  off until the person types a goal. No line counts days or names a lapse.
  Someone who writes a goal and wants no chart has to turn tracking off.
- **Data sovereign:** the help is one more model call. It reads the name,
  the goal and the records a search matched to the project. Its row belongs
  in `agents/build/privacy-boundary.md` when it is built, and that row has
  to list the records.
