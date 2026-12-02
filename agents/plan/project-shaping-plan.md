# Helping someone shape a project

Status: **proposed 2026-12-02, with the owner's decisions of that day
written in. Nothing on this page is built.** It covers what makes a project
ready, examples of ready and not ready, the New project dialog, and the
prompt for the help in it. The model this rests on is in
[threads-plan.md](threads-plan.md#the-model-from-2026-12-01) and the words
are in the [glossary](../build/glossary.md). The dialog is drawn on the
Claude Design canvas "Project page with tracking" (private to the owner),
on the board "Create project". Every example here is invented.

Delete this plan when the dialog ships. What survives is the prompt in its
skill folder and a manual page.

## What the owner decided on 2026-12-02

- **An Active project needs a goal with an end date.** Backlog is later,
  not now, and it is not a place to keep things.
- **A project has a name and a goal, and no description.** Asked what
  should happen to the description, the owner answered: "rm it entirely
  imo, even from the projects page later on". The goal does its work.
- **Virtues Tracking is the one switch.** It gathers the records that fit
  the goal and shows progress toward it. The separate switch for adding
  records, called Magnet that day and Adding before it, is merged into it.
  This makes automatic adding the default for every Active project, which
  replaces the 2026-11-17 choice of Manual as the default.
- **Tracking looks back once when it turns on.** Your server goes over the
  person's records since the project started and adds the ones that fit,
  so the chart is not empty.
- **Tracking starts on** for a project created with a goal and an end date.
  The person can switch it off in the dialog.
- **The help never advises against tracking.** The owner: "dont suggest
  against trakcing ever".
- **Your server reads the shape from the goal** and shows an example chart
  so the person can see what they are setting up.
- **A general interest lives in a folder in Pinned:** a shelf in the
  sidebar for shortcuts, one level deep, with no goal, state or tracking.
  Your assistant does not treat it as a subject. It is built after the
  project work.
- **A project leaves Backlog when the person presses Start on its page.**
  The page has the same goal field and help as the dialog. No task is added
  to the Tasks list in the meantime.
- **The help runs when the person pauses typing,** about a second after
  they stop, on the Lite slot.
- **The help may be given the person's records.** The owner: "everything
  and anything can go to the model if needed". A search in code finds the
  records that match the project, and the model is given what it needs of
  them.

## What the person sees

1. The dialog's title is "New project", with one line under it.
2. Only the name is required. With a name alone, the main button reads
   "Add to Backlog".
3. There is one field after the name: Goal.
4. When the goal has its parts, the shape appears as pills under it: what
   is counted, the line, each period when there is one, and the end date.
   Each pill can be changed.
5. Under the pills is an example of the chart this shape draws, in gray,
   with its label.
6. One line says what your server will count for this goal.
7. The Virtues Tracking switch follows, on. With no goal it is off and says
   what it needs.
8. Links are last. The main link comes first, in darker text with a small
   dot, and the others are gray. No link takes the accent color.
9. With a goal and an end date, the main button reads "Create project" and
   the project starts Active. "Add to Backlog" stays available beside it.
10. When the name matches a subject the person has a page for, a line
    offers to link the project to it.

## The wording

| Where | Words | Status |
|---|---|---|
| Line under the title | "Give it a goal and an end date, or add it to Backlog." | approved |
| Empty Goal field | "What do you want done, and by when?" | approved |
| Label above the example chart | "Example of your chart" | approved |
| Line about what is counted | "Counted from calendar events named Morning reading, or when you check off the task." The names change with the goal. | form approved |
| Button with no goal | "Add to Backlog", drawn as an outline button wherever it appears | approved |
| Button with a goal and an end date | "Create project" | draft |
| Line when the name matches a subject | "You have a page for Lakeside Design Conference." with "Link to it" and "Not now" | approved |
| Line under an empty goal | "A project needs something to get done and a date." | chosen by the plan's author at the owner's request |
| Switch, on | "Your server links the records, chats, messages and transcripts that fit, and shows your progress toward the goal." | written from the owner's description; he answered "Good" when asked if it was right |
| Switch, with no goal | "Needs a goal with an end date" | draft |

The dialog has no footer line that says where the project will start. The
button's own words say it.

## When a project is ready

A project is ready to be Active when its goal has three parts. They are the
three parts of a shape.

| Part | The question it answers | Example |
|---|---|---|
| What is counted | What gets done, or what is measured? | reading sessions, dollars spent, tasks done, the time you fall asleep |
| The line | At least, at most, or between? | at least 3, under $300, by 11 PM, between 7 and 9 hours |
| The end | By when, or each period until when? | by March 3; each week until May 15 |

A goal with all three is ready. A goal missing one part gets one question
about that part. A project with no goal is added to Backlog.

## Examples

All invented.

| What was typed | What it is | What your server does |
|---|---|---|
| "Conference talk". Goal: "Give the talk on March 3 with every step done." | Ready. Tasks done, all of them, by a date. | Shows the pills and a chart that rises toward March 3. |
| "Morning reading". Goal: "Read for 30 minutes on Mon, Wed and Fri until May 15." | Ready. Sessions, at least 3, each week, until a date. | Shows a bar for each week of the term. Says it counts calendar events with that name or the task being checked off. |
| "Eating out". Goal: "Spend under $300 a month eating out, through June." | Ready. Dollars, at most 300, each month, until a date. | Shows each month against the line. Never shows a pass or a fail for a single day. |
| "Sleep". Goal: "Be asleep by 11 on weeknights until March 7." | Ready. A time of day, at most 11 PM, each day, until a date. | Shows a dot for each night against the line. Offers to count lights out as well, since that is the part the person does. |
| "Weight". Goal: "Reach 180 lb by June 1." | Ready. A reading, at most 180, by a date. | Shows readings as a trend toward the date. Offers to count an action beside it. |
| "Guitar". Goal: "Play most evenings until June 1." | Ready. Evenings played, at least 4, each week, until a date. | Asks which number "most" means, then shows a bar for each week. |
| "No drinks on weeknights until April 30." | Ready. A total, at most 0, each week, until a date. | Shows a count for each week. Never shows days since. |
| "Learn Spanish". Goal: "Be fluent." | Not ready. Nothing is counted and there is no date. | Asks one question: "What would you do each week, and until when?" |
| "Get healthier". No goal. | Not ready. | Says a project needs something to get done and a date. The button reads "Add to Backlog". |
| "Lakeside conference work". No goal. | A subject. The name matches an organization the person has a page for. | Offers to link the project to that page. The goal field still asks what needs doing and by when. |
| "Renew passport". | One step. | Says this looks like a single task and offers to add it as a task. |
| "Model trains". No goal. | A general interest. | Says there is nothing to finish here and offers a folder in Pinned. |

## Rules for the help

- It proposes and the person decides. It never writes or rewrites the
  goal. The sentence stays the person's.
- It asks one question at a time, and only for the missing part.
- It says what it will count. When it can count nothing, it says so before
  the project is made.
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

The model returns data, and the dialog draws the pills, the chart and the
lines from it. The server checks the date, the line and the period before
anything is shown.

```text
You help someone set up a project in Virtues. A project is something they
want done by a date. You read what they have typed and say what shape the
goal has. You do not write the goal for them.

You are given: the project's name, its goal, today's date, the names of
subjects the name matched (possibly none), and the person's records that a
search found for this project (possibly none), each with its kind, title
and day.

A goal has a shape with three parts.
- counted: what gets done or measured. It is a total when it adds up
  (times, minutes, dollars, tasks). It is a reading when it is a level or a
  time of day (a weight, a balance, a bedtime).
- line: at least, at most, or between two values.
- end: a date. A goal can also be judged each day, week or month until
  that date.

Decide what the entry is.
- project: there is something to get done or keep to.
- subject: the name is a person, place, organization or object they have a
  page for, and no goal says what to do.
- task: it is one step.
- interest: it is something they like or follow, with nothing to finish.

Then fill in what you can.
- If the goal has all three parts, return the shape.
- If one part is missing, return the parts you found and one question
  about the missing part. Ask about one part only.
- If there is no goal, return no shape and no question.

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
  "is": "project" | "subject" | "task" | "interest",
  "shape": {
    "counted": string,
    "kind": "total" | "reading",
    "line": { "at": "least" | "most" | "between", "value": number | string, "upper": number | string | null },
    "each": "day" | "week" | "month" | null,
    "until": "YYYY-MM-DD" | null
  } | null,
  "missing": "counted" | "line" | "until" | null,
  "question": string | null,
  "counts_from": string[],
  "offer": string | null
}
```

## Open

1. What one dialog costs. The help runs several times while someone types,
   so it has to be measured before it ships.
2. The lines marked draft in the wording table.
3. What chats in a project follow now that there is no description. The
   column `app_projects.instructions` holds it today, and every chat in the
   project is given it.
4. How far back the look-back goes when a project is given a start date
   earlier than the day it was made.
5. What happens to a record the look-back or the daily gathering adds
   wrongly: the person removes it and it stays removed, and whether the
   chart then says anything.

## What each persona gets

- **Narrative seeker:** their goal stays a sentence in their own words, and
  the help is one question or one line.
- **Quantified self:** they see the shape and an example chart before the
  project exists, learn what will be counted, and get a chart that is not
  empty on the first day.
- **Tech prosumer:** a dialog that understands a typed goal is worth
  showing someone. Its polish is not judged yet.
- **Recovery:** only a name is required, Backlog asks for nothing, the
  switch can be turned off, and no line counts days or names a lapse.
  Tracking starts on, so someone who does not want a chart has to switch it
  off.
- **Data sovereign:** the help is one more model call. It reads the name,
  the goal and the records a search matched to the project. Its row belongs
  in `agents/build/privacy-boundary.md` when it is built, and that row has
  to list the records.
