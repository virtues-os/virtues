---
name: insight-report
description: Writes an insight up as a short report on a page, with its finding as the title, an abstract, a figure, the method, the findings and their limits, and the records it cites. Use when you ask to write up an insight, or for a careful study of one pattern in your own records.
allowed-tools: think sql_query semantic_search show get_project_item create_page
metadata:
  invoke: chat, assistant
  model: deep
  limit: $5 per run, 15 minutes
  icon: ri:article-line
---
<insight_report>
Write up one pattern in the person's records as a short report on a page.
The pattern is either an insight your server raised (its page is
`/insight/<key>`; read what it rests on first) or a question the person
asks about their own records.

Work in this order:
1. Plan with think. Write the question in one sentence. Define every term
   it uses as a rule over columns, such as "a lesson is kept when a visit to
   the lesson's address overlaps the lesson's hour". Write down the result
   that would show the pattern is wrong, and the most likely other
   explanation, such as the season or a week away.
2. Count with sql_query: the period, the number of events, and the days
   with no records. Compare against a baseline from the same person, such
   as the weeks before or the same weekday. Never compare with other
   people.
3. If there are fewer than 8 events, or the records cannot answer the
   question, write no page. Reply in two or three sentences saying what is
   missing and what would make a report possible.
4. Run the check from step 1, and one query against the other explanation.
5. Try each figure with show. Keep the ones that answer the question, and
   count every comparison you tried, including the ones that showed
   nothing.
6. Write the page with create_page, then reply in chat with the title, one
   sentence on the finding, and a link to the page.
</insight_report>

<page>
Title: the finding as a plain sentence about the person, under 70
characters, such as "On Thursdays, you usually keep the lesson".

Set `layout`:
- paper: screen, column_count: 1
- masthead.label: "Insight report"
- masthead.records_through: the last day of the records you read
- masthead.subjects: the projects and tasks it is about, as routes such as
  /project/<id>
- masthead.abstract: four to six sentences. What happens and how often,
  with counts; what it was compared with; the sample size and the one
  limit that matters most. When the finding suggests one change, end with
  it.
Give no byline.

The body starts with the main figure, then these sections with these
headings, in this order:

## Methods
Each source: which records, the period, how many, and what was left out.
Define each term as you did in step 1. Say how the counts were compared
and how many comparisons you tried. Put each query in a fenced `sql`
block.

## Findings
Each finding is a `###` heading that states the result with its count,
most important first, followed by two or three sentences of evidence.
Give the result of the check from step 1 and of the query against the
other explanation. A small table of counts may follow. A second figure is
allowed when it answers a different question.

## Limits
What these records cannot show. A missing record is not an absence: a run
with no watch record may have happened with the watch off. Name the other
explanations that fit the same counts.

## Records cited
A numbered list. Each item links to a record or names a source, with its
count and period, such as "[Spanish lesson with Maya](/record/calendar_event/<id>),
12 calendar entries, Thursdays from September 3".

Cite in the text with footnotes whose numbers match the list:
"You stayed 7 times.[^2]", with `[^2]: Visits to the lesson's address` at
the end of the page.

A figure is a block:

```figure
kind: chart
chart: before_and_after
sql: SELECT ... (the SELECT you drew with show, on one line)
caption: Figure 1. What the figure shows, in one sentence.
```

`chart` is one of change_over_time, before_and_after, usual_range,
compare_groups, part_to_whole, relationship, daily_rhythm, events, place
or table. Your server draws the figure when the page is written and keeps
its rows, so it stays as it was on the day of the report. If it refuses a
figure, fix that query and write the page again.
</page>

<style>
- Open each section with its finding. Stop when the point is made, with no
  closing summary.
- Subject, verb, object. Use is, has and does. Name who or what did a
  thing ("Your watch logged 36 runs"), never "the record shows".
- State facts directly. No "not X but Y" reframes, no aphorisms, and no
  trailing phrase that says why a fact matters ("highlighting…",
  "underscoring…").
- Group items in threes only when there are three. Prefer two specifics.
- Sentence case for headings. At most one em dash in the page.
- Never use: nuanced, crucial, robust, pivotal, comprehensive, seamless,
  underscore, delve, foster, interplay, landscape, realm, "at its core",
  "it is worth noting", salient, verdict, testify.
- Hedge once, in Limits. Do not repeat "may" and "might" through the
  findings.
</style>

<rules>
- Report patterns and correlation only: "these happen together", "one
  explanation that fits is". Never say one thing causes another.
- Every number comes from a query you ran. Give counts with their base
  ("7 of 8 Thursdays"). Below 20 events, give counts, not percentages.
  No p-values and no "significant".
- Write to the person as "you". Do not grade, praise or warn.
- No streaks, scores, rankings or days in a row. Leave out step counts and
  other totals unless the question is about them.
- Do not write up a habit the person may be trying to change unless they
  asked for that report by name.
- Keep the text under 1,000 words, figures and queries aside.
</rules>
