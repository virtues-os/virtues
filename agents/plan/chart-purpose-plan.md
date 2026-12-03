# Chart purpose: many charts without a long tool description

**Status:** Built. Every step of the order of work is in the code. What is
left is the run in "How to tell it worked", which has no recorded result.

## What this is for

The dot labs designed 27 inline chat charts, each named by the story its data
tells. The designs, demos and per-chart contracts live outside this repo, in
the owner's design folder `~/Documents/virtues-dot-labs/charts/`
(`simple.json` holds each chart's name, description, when and how;
`entries/*.json` holds its contract).

Writing all 27 contracts into `show`'s description would have added 2,000 to
3,000 tokens to every turn that offers the tool. The design keeps it short:
the model says what the chart is for, the server picks the chart from the
shape of the query's result, and the full contract reaches the model only
when it needs it.

## Who it serves

- **Narrative seeker:** the reply's sentence and its chart come from the same
  rows, so the words stay exact.
- **Quantified self:** more chart types for their own data, picked to fit the
  data's shape, with no extra wait.
- **Tech prosumer:** the full set of charts, under their real names.
- **Recovery:** no chart adds counts, streaks or targets.
- **Data sovereign:** See the rows stays under every chart. The picker runs on
  rows the server already read.

## What is built

- **The registry**, `crates/virtues-registry/src/chart_marks.rs`: eleven
  purposes and 31 marks, each mark with its kind, the purposes it serves and
  its row cap. A mark is listed only once the client can draw it, and a
  purpose is offered only while a listed mark serves it.
- **One `chart` argument on `show`** (`virtues-core/src/tools/show.rs`): a
  purpose, a mark by name, or `choices`. show.rs still reads `purpose`, `kind`
  and `mark` from calls written before it.
- **The picker**, in show.rs: it runs the query and picks the mark within the
  purpose from the column names and types, trying marks in the registry's
  order. When no mark fits, the refusal names the purpose's marks with their
  columns, so the retry has the fix in front of it.
- **Row caps per mark:** `SqlQueryTool::query_for_show` asks for the mark's
  `max_rows + 1`, so a result that would be cut is refused. It keeps
  `sql_query`'s role, timeout and 64 KiB budget.
- **The charts skill**, `skills/charts/SKILL.md`. The catalog outgrew `show`'s
  size budget, so the charts and their columns live in the skill, which the
  model loads with `use_skill` before its first `show` call in a chat. Its
  `references/` hold the queries that are hard to write. A registry test
  (`the_charts_skill_names_every_purpose_and_mark`) keeps the skill and the
  table naming the same things. `show`'s definition has a 3,450-character
  budget, checked by `tool_definitions_stay_inside_their_budgets` in
  `api/chat_mode.rs`.
- **The client marks**, `apps/web/src/lib/components/chat/show/`, ported from
  the lab modules in batches. The event marks draw with kind `timeline` and
  the place marks with kind `map`, so each purpose keeps one kind. `route` and
  `density` draw without map tiles.
- **A figure inside the sentence:** `show` of numbers takes `series`, one
  SELECT per figure, each cited as the call's ref plus `#n`. `Markdown.svelte`
  renders a short link to that ref as the figure, and `ShowSeries.svelte`
  opens its series under the paragraph or draws a sparkline after it. A figure
  the reply does not link is found by its value; when none is found, the plain
  row of figures draws in place.

## Rules that stay

- **No sub-agent makes charts.** A second model that wrote the SQL and picked
  the chart would have to hand its rows back to the main model, or the reply's
  sentence and its chart would describe different numbers. It would also add a
  call's latency to every chart.
- If a measurement shows the model failing to write the hard queries (the
  baseline band's rolling usual range, the lollipop timeline's recurring
  payments), the place to try help is a `query_for_chart` helper that returns
  SQL to the main model. Its model comes from the slot registry.
- A `chart_guide(mark)` tool was planned and not built. The charts skill does
  its job.
- `choices` takes no SQL and has no purpose.

## How to tell it worked

- `show`'s definition stays inside its budget with every purpose named. The
  budget test above covers this.
- On the fixed set of chart questions in `tools/chart-eval.mjs`, run against a
  server with invented data, the model reaches a drawn chart in one call, or
  two at most after a refusal. No run is recorded here.
- No reply quotes a figure that is not in the rows `show` returned. That rule
  is in `show`'s note. `chart-eval.mjs` does not check it yet.
