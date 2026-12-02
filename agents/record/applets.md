# Applets

Written 2026-09-29 as the design record of applets: one primitive for
everything the server runs. Applets were renamed skills on 2026-11-30
([skill-rename.md](skill-rename.md)), and the current contract is
[`../build/skill-shape.md`](../build/skill-shape.md). This page keeps what
the contract leaves out.

## The approval rule was overruled

The first design said: "No path exists from model output to an enabled,
scheduled row without a user-surface action." A scheduled applet made in
chat stayed off until the owner turned it on.

What the code does now (`virtues-core/src/tools/skill_setup.rs`):

- A skill set up from chat starts on, with no approval step (decided
  2026-10-06).
- A skill with a prompt and no daily limit gets `$1 per day`.
- A failed check creates nothing.
- `virtues skill put` does the same from the CLI and turns the skill on
  unless told `--off`. Decided 2026-10-05: a command from an outside agent
  counts as the owner's approval within that agent's session.
- A skill has no permissions of its own beyond its tools (decided
  2026-10-28).

The first build broke its own rule three ways: an edit enabled its own
applet, a draft that failed its check was promoted when folders were
reloaded, and a deleted applet returned from a folder left on disk.

## Limits

**A limit that is advertised and not enforced is worse than no limit**,
because the owner reads it as protection. `timeout` was advertised for
months while the runner read only `timeout_s`.

- A skill writes one `limit` key, such as `$1 per run, $3 per day, 10
  minutes`. The parser refuses any phrase it cannot read
  (`skill_templates/skill.rs`), and the runner enforces all six kinds
  (`skill_runner/limits.rs`): spend per run, spend per day, runs per hour,
  runs per day, a wall-clock timeout and steps per pass.
- Spend is checked against the gateway's cost for each call, outside the
  model. A crossed ceiling records the run as `budget_exceeded`.
- "Run now" is exempt from run-count limits and never from spend limits.
- Pausing a skill after a period of inactivity was rejected: nothing the
  owner turned on turns itself off.

## Wake and gate rules that still apply

- A skill runs one at a time. A wake during a live run records a `skipped`
  run. A gate that returns no rows stops the run with no run row, so a
  two-minute poll does not bury the history.
- A gate reads local state only. A gate that fetches is a run.
- A message is not gated, because a message is new input. "Run now" is
  gated.
- A schedule that fires daily or less often catches up one missed slot. A
  more frequent schedule waits for its next tick.
- **Trap:** a gate on the clock breaks catch-up. A 7 am skill gated on
  `hour < 8` is skipped on the morning the server woke at 9:30. Gate on the
  day.

## Rejected designs

- **A tagged-enum `spec`.** Models handle widely used formats better than
  a custom seven-arm union. Flat keys won.
- **A declared `runtime` field.** A manifest could declare one kind while
  its fields meant another. The kind follows from which keys are set.
- **Run state on disk, or SQLite in the folder.** Either would change files
  on every run and cut the data off from `data_*`. What changes when a
  skill runs lives in Postgres, and what changes when it is edited lives in
  the folder.
- **`CREATE TABLE IF NOT EXISTS` as the way to change a table.** It adds
  nothing to a table that exists, so the model believed a column was there
  and the run failed every night. Setup now takes every table the skill
  wants and writes only what is missing as the next numbered migration
  (`tools/skill_schema.rs`).
- **A color per applet type.** The kind is derived, so there is no stable
  type to color.
- **Reply-to-iterate threads.** A reply as input and a reply as an edit
  collide. A skill's composer takes input, and edits happen in chat.
- **A sandboxed-Python hatch**, rejected in September as a second runtime.
  Overruled in part: the assistant still writes no scripts, and code a
  person puts in the state root runs in a sandbox
  (`skill_runner/sandboxed.rs`).
- **Chaining through `parent_run_id`.** The column was never written and
  migration 0011 dropped it. Composition returned as the `after <skill>`
  trigger.
