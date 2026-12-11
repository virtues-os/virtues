# Settings a skill declares

**Status:** proposed 2026-12-09, revised the same day after an audit against
the code. All six slices are built; slices 3 and 4 were tried on a scratch
server, and none has run on a real server. The manual page waits for a
release. The owner made both decisions listed at the end on 2026-12-09:
inline syntax, and values in the skill's row. Delete this plan when settings ship;
what remains is the section in [skill-shape.md](../build/skill-shape.md)
and a manual page.

A skill cannot ask for a setting today. A person can change a skill's
prompt, schedule, limit and model, and can give it a key it names in
`secrets:`. There is no way for a skill to say "how many items, 3 by
default" or "which city" and have the person fill it in. This plan adds one
metadata key, `settings`, that declares a skill's settings with their types
and defaults.

## What the code has today

- **`input.config`** is the skill's config from its file (`limits`,
  `model_slot`, `models`) laid over the state the code returned last run
  (`input_config` in `virtues-core/src/skill_runner/mod.rs`). Every shipped
  skill that reads it reads a cursor or a cache (`history_id`, `newest_id`,
  `calendars`, `older_done`). None reads a setting.
- **Reconcile** rewrites every skill's row from its file, shipped or not
  (`upsert_row` in `virtues-core/src/skill_templates/mod.rs`). It removes
  the file-owned config keys (`limits`, `model_slot`, `models`, `each`,
  `allowed_tools`, `net_hosts`, `websites`) and lays the file's over what is
  left, so row-only keys such as the chat a skill was made in survive.
- **The skill edit path** (the `config` arm of `apply_patch` in
  `virtues-core/src/skill_templates/skill.rs`) refuses any `config` key
  except `limits` and `model_slot`.
- **`secrets:`** names box-wide keys in capitals, such as `OPENAI_API_KEY`.
  A key is stored once in the `credentials` table (kind `env`) and shared by
  every skill that names it. Every declared key reaches the code as an
  environment variable (`declared_env_secrets`), and a key that is not set
  fails the run with "Add OPENAI_API_KEY in Settings, under Keys." The
  skill's page lists them as "Keys it needs". No shipped skill declares one
  yet.
- **An override** of a shipped skill is `<state root>/overrides/<name>.md`,
  merged by `overlay`. It may change `description`, the prompt, and the
  metadata keys in `OVERRIDE_METADATA` (`trigger`, `limit`, `model`,
  `invoke`). When any part of an override cannot apply, the whole override
  is dropped and the shipped file is used, with only a log line
  (`read_skill_folder`). When the merged file fails to parse, the skill does
  not load at all.
- **A gate** is one SQL string run read-only on the reader login, with an
  optional `WITH new_rows AS (…)` put in front of it
  (`skill_runner/run_sql.rs`). It takes no parameters.
- **A skipped run** already exists (`SkillRunStatus::Skipped`, used when a
  gate returns no rows or a previous run is still going). The Inbox shows
  only skills whose latest run failed, so a skipped run adds no Inbox item.

So the only way to change a number written in a shipped prompt is to
override the whole prompt. From then on the person runs a frozen copy, and
later fixes to the shipped prompt no longer reach them. The skill page
shows this as prompt drift. Settings remove the need for most of those
overrides.

## What other skill systems do

The Agent Skills spec, which `SKILL.md` follows, has no settings. It treats
a skill as instructions and scripts that read arguments, environment
variables or stdin. Products that run skills for people who are not
developers add a declared list:

- MCP bundles declare `user_config` in the manifest. The host builds a form
  from it, keeps fields marked `sensitive` in the OS keychain, and fills
  `${user_config.key}` into the server's arguments and environment.
- Claude Code plugins declare `userConfig` in `plugin.json` with the same
  `sensitive` split.
- Raycast declares typed `preferences` per command or per extension
  (text field, password, checkbox, dropdown, file, directory). Required ones
  must be filled before the command opens.
- OpenClaw keeps settings outside the skill, in the host's JSON config keyed
  by skill name (`enabled`, `env`, `apiKey`). A skill lists the environment
  variables and binaries it needs, and one whose needs are unmet is hidden.

This plan takes the declared list and the generated form. It does not
take the secret type those systems put in the same list: their secrets
belong to one extension, while a Virtues key is shared by every skill that
names it, so `secrets:` stays its own list. It also does not hide a skill
with an unfilled setting; the skill stays visible and says why it did not
run.

## The design

### The key

One string under `metadata`, in the style `limit:` already uses, so the file
stays valid under the spec (metadata values are strings):

```yaml
metadata:
  settings: items (number 1-10, 3), city (text), units (metric | imperial, metric)
```

Each entry is a name, then its type in parentheses, then an optional
default after a comma inside the parentheses. Entries are split on commas
outside parentheses.

| Type | Written | Value |
|---|---|---|
| number | `number`, or `number 1-10` with a range | a number inside the range |
| text | `text` | one line of text |
| choice | `a \| b \| c` | one of the listed words; a yes/no setting is `yes \| no` |

A name is lowercase words joined by `_`. A setting with a default is
optional. A setting without one is required. A text default that contains
a comma or a parenthesis is written in double quotes:
`place (text, "Elmridge, VT")`. The reader refuses a malformed entry with a
sentence that says what is wrong, as it does for every other key.

### Where values live

In the skill's row, as `config.settings`, for every skill. `settings` is
not one of the file-owned keys reconcile removes, so a value survives every
reconcile, the way the chat a skill was made in does. A PATCH writes it,
as a PATCH writes `enabled` and `memory` today.

The declaration (names, types, defaults) comes from the file and is read on
every reconcile. When a run starts, the server lays the row's values over
the file's defaults and drops any value whose name is gone or that no
longer fits its type, with a sentence for each (logged today; the skill's
page shows them in slice 3). So:

- A shipped change to a setting the person did not touch reaches them.
- A shipped change that renames or retypes a setting loses only that one
  value, and the run says so.
- Rolling the server back to a release without settings leaves the row
  value unread and harms nothing else.

### How a run gets the values

- **Code** gets `input.settings`, a flat JSON object of every setting with
  its value or default. It stays apart from `config`, which the code
  returns as state.
- **A prompt** gets each `{{name}}` filled in before the run. The `skill`
  tool's `setup` refuses a prompt with a `{{name}}` that has no setting.
  Reconcile does not refuse it, since a merged override with a stale name
  would then stop the whole skill from loading; it leaves the text as
  written and notes it on the skill's page.
- **A gate** may read a one-row `settings` table put in front of its SQL
  beside `new_rows` (`WITH settings AS (SELECT $1::numeric AS items, …)`),
  with every value bound as a query parameter. Since nothing is pasted into
  the SQL, text settings are safe there too.

### A required setting that is empty

The run is recorded as skipped, with a summary that names the setting, and
the skill's page shows it beside "Keys it needs". There is no Inbox item and
no reminder. A missing key is skipped the same way, with its existing
sentence, because a failed run puts an item in the Inbox until a run
succeeds, and a key nobody has added yet is not a failure. Both checks are
`skill_runner::unready`. A data trigger asks it before taking rows, so the
rows wait for the skill to be ready instead of being used up by a skipped
run.

### The skill's page

A settings section built from the list, one field per setting, labeled from
the name (`items` shows as "Items"):

- number: a number box with its range
- text: a text box
- choice: segmented buttons, since the appearance work ruled out dropdowns

A changed value saves at once.

### Chat

The `skill` tool follows the line its actions already draw: `setup`
writes the file, `edit` writes what the server keeps beside it.

- `setup` takes `settings` as text and declares the list. It refuses a
  `{{name}}` in the prompt that has no setting, and a built-in skill's
  `settings`, which an override cannot change.
- `edit` takes `patch.settings`, an object of values by name, with null
  returning one to its default ("make my morning brief three items" is one
  call). It goes through the same check as the page.
- `get` returns each setting with its value, so the model has the exact
  names.
- The tool's lines for `get` and `edit`, and new-skill's setup guide, say
  this. `/api/mcp` does not offer `edit`, so an outside agent can declare
  settings and not set their values.

## Slices

1. **Overrides drop less.** Before anything else, and released on its own:
   `overlay` applies what it can and drops only the parts it cannot, with a
   note shown on the skill's page, instead of dropping the whole override
   with a log line. This fixes a problem that exists today, and it means a
   later rollback to this release keeps a person's prompt and schedule
   edits.
2. **Reader and delivery.** Parse `settings` in `skill.rs` with the type
   table and its refusals. Lay row values over defaults at run start, with
   the drops noted. `input.settings` on `SkillInput`. `{{name}}` filling for
   prompts and the `settings` table for gates. The skipped run for an empty
   required setting and for a missing key. Unit tests for each type, each
   refusal and each drop.
3. **The page and the PATCH.** The settings section in
   `apps/web/src/lib/components/skills/SkillSettings.svelte`, and the edit
   route accepting `config.settings`. Built as one field per setting among
   the page's other fields, each saving when it changes: a number box with
   its range, a text box, or a segmented control for a choice. An empty box
   returns the setting to its default. The edit route checks every value
   against the skill's declaration before it writes any, so a refused
   value saves nothing and the page shows the server's sentence.
4. **Chat.** `settings` on `setup` to declare, `patch.settings` on `edit`
   to set values, settings in `get`, and the tool description.
5. **First users.** Built. clarity-review has `conversations (number 1-5,
   3)`. Its description no longer names a number, and its query still
   reads six rows, which covers five and the conversation the request came
   from. morning-brief, weekly-review and meeting-prep each have
   `max_words` for the length a person reads every day, with their old
   limits as defaults. The other shipped prompts' numbers are cost ceilings
   or define the skill (a weekly review's seven days), so they stay. A
   `/name` turn and a prompt `use_skill` loads now get their settings
   filled in too (`skill_templates::fill_settings`); before this slice only
   a run did.
6. **Docs.** Written: the `settings` section and the PATCH and setup
   rules in `agents/build/skill-shape.md`, the key and a rule in
   `skills/AGENTS.md`, and `input.settings` and field ownership in
   `skills/AUTHORING.md`. The manual has no page about skills today, so a
   page on changing a skill is written once this is in a release.

Slice 1 goes first. 3 and 4 can go in either order after 2.

## What each persona gets

- **Narrative seeker:** asks in chat ("fewer items in the morning brief")
  and never sees a form. Shipped prompts keep improving because fewer
  people have to override them.
- **Quantified self:** the numbers that shape a report (how many items, how
  many days back, which units) become fields they can set exactly.
- **Tech prosumer:** skills they write or share can ask for real settings,
  with a generated form, the way extensions in other products do.
- **Recovery:** an empty required setting or a missing key skips the run
  quietly and creates no Inbox item.
- **Data sovereign:** every value is on the skill's page and in one column
  they can read with SQL, and keys stay in the encrypted table.

## Not in this plan

- A different value for each connected account of a `source:` skill.
- Settings that depend on other settings, or validation beyond a number's
  range and a choice's list.
- Settings read by a view (`view.html`), for example as `virtues.settings`.
- Settings typed as a date, a file or a list of values.
- A secret type. Keys stay in `secrets:`.

## Known limits

- A skill that declares settings, imported to a server older than slice 2,
  loads with the key ignored (the reader logs metadata it does not know),
  and its prompt reaches the model with `{{items}}` unfilled.
- A person's frozen prompt override does not pick up a placeholder the
  shipped prompt adds later. That is the existing cost of overriding a
  prompt, and the page already shows it as drift.

## Decisions

1. **How the list is written.** Decided 2026-12-09: inline, a one-line
   string under `metadata`, as above (owner: "inline"). A separate
   `settings.json` in the skill's folder, as MCP bundles do, was the other
   option.
2. **Where values live.** Decided 2026-12-09: the skill's row (owner: "go
   tit yes", agreeing to the recommendation). The override file was the
   other option. It is plain text in the state root, but a value the
   server cannot read there puts the person's other edits at risk, and a
   server rolled back to a release without settings would refuse an
   override that holds them. An authored skill has no override, so its
   values would need a second home anyway. The row has none of these
   problems, and values are state the box keeps beside the file, like
   `enabled` and `memory`.

## References

- [Agent Skills specification](https://agentskills.io/specification)
- [MCP bundles](https://github.com/modelcontextprotocol/mcpb)
- [Claude Code plugin manifest](https://code.claude.com/docs/en/plugins/manifest-reference)
- [Raycast preferences](https://developers.raycast.com/api-reference/preferences)
- [OpenClaw skills config](https://docs.openclaw.ai/tools/skills-config)
