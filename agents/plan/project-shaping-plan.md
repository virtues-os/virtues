# Setting up Virtues Tracking for a project

Status: **proposed 2026-12-02, revised 2026-12-04. Nothing on this page is
built.** It covers the short setup that opens when Virtues Tracking is
turned on: what your server works out from the goal, what it asks, what it
hands back to the app, how the count is made, and the prompt. The words
are in the [ontology](../build/ontology.md). The project page it sits on
is in [project-page-plan.md](project-page-plan.md), and what a project's
records are for is in [project-story-plan.md](project-story-plan.md).

The design is the board "Virtues Tracking: the setup when you turn it on"
on the Claude Design canvas "Project page with tracking" (private to the
owner): <https://claude.ai/artifact/L12JYbCM2YWuwNzUkvwXPq>. Every name on
it and on this page is invented.

Delete this plan when the setup ships. What survives is the prompt in its
skill folder and a manual page.

## Why the setup exists

Virtues Tracking counts a project's tasks today and reads nothing else. A
project with a goal and one task shows that one task as its whole
progress, and a project whose goal names nothing to count shows nothing.
Turning the switch on asks nothing and drafts nothing.

The owner, 2026-12-04: "it should have prompted me to really define and
explore the project state and what needs to be done", and "Shouldn't it
help act like a project manager for me". He asked that it know who or what
the goal covers and treat that list as the definition of done.

## What the owner decided

On 2026-12-04:

- **Turning tracking on opens a short setup.** He answered "yes" to
  "Turning tracking on opens a short setup", and of the board, "I like
  this".
- **Your server works out what the project needs and guides the person.**
  He named what to keep: "the ease of use thats great about the ai
  'understanding' innately what needs to be done to 'guide the user' to a
  'good proejct' experience".
- **The kinds of project are examples for the model.**
  He asked: "can we just generally have a few good examples for AI to use
  and take and understand how to guide the user?" No code names a kind of
  project.

On 2026-12-03:

- **Virtues Tracking counts by a rule.** "Virtues tracking needs a more
  specific and refined set of records that largely even could be
  deterministic through SQL queries". Your server proposes what counts
  once, and after that the count is a query, with no model call for each
  record.
- **Counts first.** The first version counts things the person does:
  sessions, events and tasks. A reading such as a weight or a bedtime, and
  a sum of money, come later.
- **Virtues Tracking keeps notes of its own and shows only a headline.**

On 2026-12-02, still standing:

- **A project needs only a name.** A goal is optional, and so is its end
  date. A goal is needed for one thing, Virtues Tracking.
- **The help never advises against tracking.** "dont suggest against
  trakcing ever".
- **Your server reads the shape from the goal** and the person can change
  any part.
- **The help may be given the person's records.** "everything and anything
  can go to the model if needed". A search in code finds the records that
  match the project, and the model is given what it needs of them.

No longer part of this plan: the help running while someone types in the
New project dialog, the Smart folder switch and its first sync, and the
description. The owner removed the last two on 2026-12-03 (see the
ontology).

## What the person sees

The designer's choices, drawn on the board. The owner has seen the board
and has not confirmed each one.

1. **The goal read back.** One sentence in the serif face says what your
   server will look for, such as "Your server will look for a note sent to
   each guest by Jun 30." Each part can be pressed to change it.
2. **One question, with an answer proposed.** Your server asks only for
   what records cannot tell it. For a list, that is when one member counts
   as done, such as "When does a guest count as done?" with "The note is
   written" and "The note is sent".
3. **The list, when the goal has one.** The people, steps or options your
   server found, each with the record that suggests it, in two groups: "On
   the list" and "Not sure". The person takes one off, adds one, or types
   a correction such as "also the caterer". This is the setup by example
   the owner chose for records on 2026-12-03, used for members.
4. **Start tracking.** Every question arrives with an answer selected, so
   Next and Start tracking finish the setup in two presses.
5. **After the setup,** each member is a task in the project, and the rail
   counts members: "2 of 7 guests have a note. 5 left before Jun 30." A
   task your server checks off from a record says so and offers Undo.
6. **"Change what is counted"** at the foot of the rail opens the setup
   again. Nothing else runs the model a second time.
7. **A goal that names nothing to count** gets one question, "What would
   you do each week?", with answers drawn from records: a calendar event
   that repeats, sessions from a source, the project's tasks, or the time
   spent in the project.

The setup is a panel under the project's properties. Whether it should be
a dialog is open.

## What the model hands back

The model returns data, and the app draws the sentence, the list and the
chart from it. This structure is fixed, because the app and the count
depend on it.

| Part | What it is | Example |
|---|---|---|
| What is counted | The word for one unit, as it reads after a number. | guests with a note, reading sessions, tasks done |
| Members, optional | The list that "done" is made of, when the goal has one. Each member is a person, a step or an option, with the record that suggests it and whether your server is sure. | seven guests |
| The line | At least, at most, or between. For a list it is all of the members. | at least 3 |
| The end, optional | A date, a day, week or month the goal is judged in, both, or neither. | by Jun 30; each week |
| How it is counted | One of the ways your server can count by query, with what it matches. | a task checked off; a calendar event with a given title |

The web already draws from a shape with the first, third and fourth parts
(`apps/web/src/lib/projects/shape.ts`, `ShapeChart.svelte`), in two chart
forms: a total rising toward a line, and a mark for each period. Members
and how it is counted are new. The only shape that exists today is a
project's tasks (`tasksShape`).

## How it is counted

The model writes the rule once, at setup. After that the count is a query.
It chooses from what your server can count without a model:

- a task in the project checked off,
- a calendar event that matches a title or a series,
- a transaction with an organization,
- a session from a source, such as a workout or a lesson,
- time spent in the project (`app_project_time`).

A member is done when its task is checked off. Your server checks a task
off only when a record plainly shows it was done, and the row offers Undo
(ontology, Task). That is not built.

A project's story takes its records without words from the same rule
([project-story-plan.md](project-story-plan.md#records-without-words-the-designers-proposal-not-confirmed)).

## What code checks

- A person on a list is one code offered. Search finds the candidates and
  the model chooses among them, as an about link is made today. The model
  cannot create a person.
- The date, the line and the period are valid before anything is shown.
- The way of counting is one from the list above.
- No line the model wrote uses streak, missed, failed or overdue, or
  counts days in a row or days since.
- The result is saved with the project, so the page reads the same on
  every visit.

## Examples for the prompt

These teach the model. They are not a list it must choose from, and a goal
that fits none of them still gets a setup. All invented.

| What was typed | What "done" is made of | What your server drafts | What it asks |
|---|---|---|---|
| "Thank-you notes". Goal: "A note to everyone who came, by June 30." | A list of people. | The guests, from the invitation email and the event's attendees. | When does a guest count as done? |
| "Conference talk". Goal: "Give the talk on March 3 with every step done." | Steps toward a date. | The steps it can see in bookings and emails, and the date from the calendar. | Which steps are missing? |
| "Morning reading". Goal: "Read for 30 minutes on Mon, Wed and Fri until May 15." | A rhythm. | The calendar event it would count, and the weeks of the term. | Nothing. It says what it counts. |
| "Guitar". Goal: "Play most evenings." | A rhythm with no number. | Evenings played, each week. | Which number "most" means. |
| "Greenhouse". Goal: "Build the greenhouse." | Open-ended work. | Time spent in the project each week, until the person names steps. | What is the next thing you would call done? |
| "Which car". Goal: "Decide on a car by April." | A decision. | The options and the open questions it found in chats and saved links. | What would settle it? |
| "Learn Spanish". Goal: "Be fluent." | Nothing yet. | Answers from records: lessons on the calendar, practice sessions, tasks. | What would you do each week? |
| "Model trains". No goal. | An interest. | Nothing. Tracking is off and says it needs a goal. | Nothing. |
| "Renew passport". | One step. | An offer to add it as a task. | Nothing. |

Goals the first version does not count, which get the question from the
"Learn Spanish" row until readings and money are built: a limit such as
"Spend under $300 a month eating out", and a level such as "Reach 180 lb
by June 1".

## Rules for the help

- It proposes and the person decides. It never writes or rewrites the
  goal. The sentence stays the person's.
- It never asks for a goal. The setup opens only for a project that has
  one.
- It asks one question at a time, and only for what records cannot answer.
  Every question arrives with a proposed answer.
- It says what it will count. When it can count nothing, it says so and
  asks what the person would do each week.
- It never advises against tracking.
- It may offer a different way to count the same goal: an action beside a
  result the person does not control, or a range where falling short and
  going over both matter. It offers one of these at most.
- It never names a value for the person, never calls a goal good or bad,
  and never predicts whether they will keep it.
- It never mentions streaks, days in a row or days since, and it never
  uses "missed", "failed" or "overdue".
- Every line follows the copy rules in CLAUDE.md: second person, sentence
  case, under about 25 words, no em dashes.

## The prompt, as a draft

```text
You set up Virtues Tracking for a project in Virtues. A project is a
folder for something in the person's life, and this one has a goal. You
read the goal and the records you are given, and say what "done" is made
of and how your server can count it. You do not write the goal for them.

You are given: the project's name, its goal, its end date (possibly
none), today's date, what the project already holds (tasks, pages, chats
and linked people), the records a search found for it, each with a mark,
its kind, title and day, and the people those records name, each with a
mark.

Work out what "done" is made of. The examples below show kinds you will
meet. A goal may fit none of them, and then you still answer in the same
form.

[the examples above, each with its answer in the JSON below]

Then fill in what you can.
- counted: what gets done, as it reads after a number.
- members: when the goal covers a list of people, steps or options, the
  list. Take a person only from the people you were given, by mark. Give
  each member the mark of the record that suggests it, and say whether
  you are sure.
- line: at least, at most, or between two values. For a list, all of it.
- end: a date, a period, both, or neither. Propose a date when the goal
  names an occasion and gives none.
- counted_by: one of "task", "calendar_event", "transaction", "session",
  "time", with the words it matches.
- question: one question about the single thing the records cannot tell
  you, with two or three answers and the one you propose. If nothing is
  missing, return no question.

If the goal names nothing you can count, return no shape, and ask what
the person would do each week, with answers taken from the records.

Never suggest turning tracking off, and never say a goal should not be
tracked.

Rules for every line you write.
- Speak to the person as "you". Use plain sentences under 25 words.
- Do not praise, judge or predict. Do not name a value they hold.
- Do not use the words streak, missed, failed or overdue, and do not
  count days in a row or days since.
- Do not restate their goal in your own words as a replacement.

Return only this JSON.
{
  "counted": string | null,
  "members": [{ "name": string, "person": string | null,
                "from": string | null, "sure": boolean }] | null,
  "line": { "at": "least" | "most" | "between", "value": number,
            "upper": number | null } | null,
  "each": "day" | "week" | "month" | null,
  "until": "YYYY-MM-DD" | null,
  "counted_by": { "way": string, "matches": string | null } | null,
  "question": { "text": string, "answers": string[],
                "proposed": number } | null,
  "offer": string | null
}
```

## The acceptance test

Invented runs, kept with the prompt as the project story's are
(`virtues-core/tests/fixtures/project_story_eval.json`): a list of people,
steps toward a date, a rhythm, a goal with nothing to count, a goal that
is a limit, and a project that is one step. Each run states what the
answer must hold and what it must not say.

## Build order

1. **The structure and its checks,** on the server: the saved result, the
   members as tasks, and the count by query for a task checked off.
2. **The prompt and the acceptance test,** on the Standard slot first, then
   the cheapest slot that passes.
3. **The setup on the project page,** and "Change what is counted".
4. **The other ways of counting,** one at a time: calendar events,
   sessions, time in the project, transactions.
5. **Checking a task off from a record,** with Undo.

## Open

1. Whether each member is a task. The board draws it so. The other choice
   is a list of members kept apart from the tasks.
2. Whether the setup is a panel on the page or a dialog.
3. What happens when a goal turns tracking on by itself. The pick: the
   rail counts tasks as it does today and shows one line offering the
   setup. Nothing opens unasked.
4. What an existing tracked project gets. The same line as in 3.
5. Whether the New project dialog offers the setup, or the page does after
   the project is made. The setup needs the project's records, which a
   project has only once it exists.
6. How a member found later is offered, such as a person who joins the
   conversation the list came from. The pick: a suggestion in the Inbox.
7. Whether tracking's own notes are a file the model reads at each
   revision, and what the headline is.
8. Which slot runs it, and what one setup costs.
9. All the wording on the board.
10. A list of people is drafted from conversations and past records, since
    most people have no relationship stored. Someone the person rarely
    writes to will be missing until they add them.

## What each persona gets

- **Narrative seeker:** the goal is read back as one sentence in their own
  terms, and progress is a sentence about people or steps.
- **Quantified self:** a total that means something, a chart from the
  first day, and one line saying exactly what is counted.
- **Tech prosumer:** a setup that arrives filled in from their own records
  and finishes in two presses.
- **Recovery:** nothing asks for a goal, one question is asked at a time,
  and no line counts days or names a lapse. The switch still turns
  tracking off.
- **Data sovereign:** the setup is one model call. It reads the name, the
  goal, what the project holds and the records a search matched. Its row
  belongs in `agents/build/privacy-boundary.md` when it is built, and that
  row has to list the records.
