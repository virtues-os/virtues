# Server tasks become skills

**Status:** Decided 2026-12-13, nothing built. The owner chose to fold
server tasks into skills that day, as decision 5 of
[skill-views-plan.md](skill-views-plan.md). This plan says how, and he
answered its four questions the same day ("Decided"). The plan was checked
against the code again on 2026-12-14.

A folder with a `SKILL.md` is a skill. Today the app calls one a task when
it runs a program, lists those on their own page in Settings and opens them
at their own address. This plan removes that word and that page. What a
person called a server task is a skill that came with their server.

## What the owner asked for

On 2026-12-13, asked whether server tasks should become skills as well, he
answered: "Fold them in too".

Earlier words of his that this plan has to respect:

- On 2026-11-20: "the idea is that were trying to concat ideas and flows
  down for the user so they dont get overwhelmed". He refused "agent" as
  another word that day, and "Upkeep" as a name for the server's own work.
- On 2026-11-21 he called the syncs and the server's upkeep "tasks" and
  picked "Server tasks" as the page's name. His answer of 2026-12-13
  replaces that.
- On 2026-12-10, on the skills that came with the server: "gate users from
  accidentally toggling these on and off", because "a lot of these are the
  core ELT pipeline" and turning them off "would break the entirety of the
  app".

## What the code has today

### The rule

- `kind_of(has_view, runs_program)` in `virtues-core/src/scheduler/skills.rs`
  returns `server_task` for a skill that runs a program and has no view.
  A skill runs a program when its file has `run:`, which the API sends as
  `command`.
- Whose a skill is is a separate fact, `origin`: `user` or `ai` for one you
  set up, `source` for a copy that a connected account or device brought,
  and `system` for the rest (`origin_of`).
- 53 skills ship with the server. 38 run a program. 20 of those are syncs
  with `source:`, so your server has one copy for each connected account.
  The other 18 are the server's own: 13 start themselves (the search
  index, the backup, the day's page, the wiki's upkeep) and 5 are imports
  that run when you ask. The 15 that run no program are prompts.
- Two of the programs can also be started by the assistant
  (`day-summary-eod` and `wiki-maintainer`, with `invoke: assistant`), and
  `wiki-maintainer` has a prompt as well as a program. Both are server
  tasks by the rule.

### Where a person meets them

- **Settings, Your server, Server tasks** (`ServerTasksPage.svelte`,
  `/virtues/server-tasks`). It opens with one sentence on whether anything
  needs you, and the button that fixes it. Then two groups: "Keeps your
  accounts and devices current", with one row for each account or device
  and its programs inside, and "Builds and keeps your record". Under them
  are three folds: "Runs only when asked", "Finished" (one-time skills
  that already ran, yours included) and "For troubleshooting" (a button
  that re-reads the skill folders).
- **A row opened in place** (`ServerTaskOpen.svelte`): what it does, when
  it runs, the hosts its last runs reached, its last five runs, Run now,
  and a switch.
- **The Skills page.** Yours lists everything you set up, a program of
  yours included. Virtues lists only the prompts that came with your
  server (`cameWithServer` leaves out a server task) and ends with one
  row, "Server tasks", that opens the Settings page.
- **A source's page** lists that account's recent runs, with "All runs"
  opening the Settings page (`SourceDetail.svelte`).
- **Settings, Your server** has the row "Server tasks" under "What it
  runs", and the sentence about your server's health offers "Open Server
  tasks" (`SystemInfoView.svelte`, `settings/serverStatus.ts`).
- **Its own page** opens at `/server-task/<name>`, or
  `/server-task/google-gmail-sync.<account id>` for one account's sync. It
  is one page with no switch: when it runs, how its runs went and its
  technical details (`onePage` in `SkillDetailView.svelte`). Its path in
  the code is under Settings and not under Skills (`tabs/crumbs.ts`). No
  screen draws that path for a skill, since the window's header no longer
  names the page. A feedback note sent from the page says it came from
  Settings (`currentPageName` in `stores/feedback.svelte.ts`).
- **The word Task** is printed for a program in two places: "Delete task"
  in the delete dialog (`nounOf` in `lib/skills/kind.ts`), and "Server
  task" as a tab's label before the page loads (`ADDRESS_LABEL` in
  `tabs/registry.ts`). A right-click under Yours says Open.
- **The Inbox.** An item about a run that did not finish links to the
  skill's page (`virtues-core/src/api/attention.rs`).

### The word has two meanings

[ontology.md](../build/ontology.md) defines a task as one step, kept in
the Inbox, and already says: "Tasks are the person's own list; work the
server does on a schedule is a skill." The manual's glossary defines Task
as both: your steps, and "tasks of its own" that your server has. A person
who reads "task" in the app cannot tell which is meant without the place
it appears in.

### Where the word is written, and what it will say

The right-hand column is this plan's wording. None of it is the owner's.

| Where | Today | After | Code |
|---|---|---|---|
| The Settings page, its row in the Settings sidebar and its search entry | "Server tasks" | removed with the page | `ServerTasksPage.svelte`, `sidebar/modes.ts`, `settings/index.ts` |
| The row in Settings, Your server | "Server tasks", "What runs on its own, and how its last runs went." | "Skills", with the same line | `SystemInfoView.svelte` |
| The sentence about your server's health | "Server tasks says what happened and what fixes it.", "Server tasks says what happened to each and what fixes it.", "Open Server tasks" | "The Skills page says what happened and what fixes it.", "The Skills page says what happened to each and what fixes it.", "Open Skills" | `settings/serverStatus.ts` |
| The last row under Virtues | "Server tasks", "Account syncs, backups and search, which your server runs on its own" | removed, since the groups are on the page | `SkillsView.svelte` |
| A source's page | "All runs" opens a tab labelled "Settings · Server tasks" | "All runs" opens the Skills page | `SourceDetail.svelte` |
| While the list loads, and when it cannot | "Asking your server about its tasks…", "Your server couldn't send its tasks." | "Asking your server about its skills…", "Your server couldn't send its skills." | `ServerTasksPage.svelte` |
| A server that has run nothing | "Its tasks appear here once it has run one." | "Its skills appear here once it has run one." | `lib/skills/standing.ts` |
| The Finished fold | "One-time tasks and sites that already ran. They keep what they made." | "One-time skills that already ran. They keep what they made." | `ServerTasksPage.svelte` |
| The troubleshooting fold | "Pick up site, task and skill folders that changed outside the app." | "Pick up skill folders that changed outside the app." | `ServerTasksPage.svelte` |
| The line under the list | "Tasks and sites sign in with the keys on Your data. What you set up yourself is on the Skills page." | "Skills sign in with the keys on Your data." | `ServerTasksPage.svelte` |
| Right-click on a program of yours | "Open task" | "Open" | `SkillsView.svelte` |
| The delete dialog | "Delete task", "This removes the task and can't be undone." | "Delete skill", "This removes the skill and can't be undone." | `DeleteSkillModal.svelte` |
| A tab's label before the page loads | "Server task" | "Skill" | `tabs/registry.ts` |
| Keys | "What your sites and tasks sign in with, such as an API key.", "No keys yet. Add one when a site or a task asks for it.", "Capitals, digits and underscores, as the site or task names it." | "What your skills sign in with, such as an API key.", "No keys yet. Add one when a skill asks for it.", "Capitals, digits and underscores, as the skill names it." | `DataSettings.svelte`, `KeysView.svelte` |
| An agent key's page | "Sites, skills and tasks" | "Skills" | `DeviceView.svelte` |
| The model for background work | "Titles, summaries and scheduled tasks.", and the caption "Titles, summaries, and scheduled tasks" | "Titles, summaries and skills that run on a schedule.", and the caption without its period | `ByoPage.svelte`, `stores/modelSlots.svelte.ts` |
| The Tools setting | "Turn a tool off and your assistant won't use it, in a chat or in a task." | checked in slice 3: "task" here may mean a skill's run or a task you gave your assistant | `CapabilitiesSettings.svelte` |
| The address | `/server-task/<name>`, `/virtues/server-tasks` | `/skill/<name>`, `/skills` | `lib/skills/routes.ts` |
| Where a feedback note says it came from, on a program's page | Settings | Skills | `tabs/crumbs.ts` |
| The manual | the glossary's Task entry says your server "has tasks of its own" and sends you to Server tasks | reworded after the release (slice 5) | `docs/understand/glossary.md` |

[skill-views-plan.md](skill-views-plan.md) rewords some of the same
strings and leaves "tasks" in them, because server tasks were outside it.
Where the two differ, this plan's wording is the later one.

### Where the assistant is told the word

- The `skill` tool's description, in chat and on `/api/mcp`, opens "Skills
  are the owner's scheduled tasks, reminders, monitors, trackers and
  dashboards" (`crates/virtues-registry/src/tools.rs`).
- No prompt, capability sentence, table description or command-line text
  calls one of these a task. The 53 shipped skill files use "task" only
  for a step in the Inbox.
- For an agent working in this repo: `skills/AUTHORING.md` says a new
  program "appears in Settings, Server tasks", and
  [skill-shape.md](../build/skill-shape.md) states the rule with the words
  site and server task.

### Turning one off

Every switch that turns off something that came with your server asks
first (`mayTurnOff` in `lib/skills/turnOff.ts`). For a program the question
is built from the skill's own description: "Keeps search working on
meaning, so you can find things you can't name exactly. That stops while it
is off, and the pages, search and answers that use it get nothing new."

## The shape

### The words

- Everything in a skill folder is a skill. A sync, the search index and a
  backup are skills that came with your server.
- A task is one step in your Inbox. Nothing else is called a task.
- No new noun is added. Where the server's own skills need a heading, the
  page uses the two it has today: "Keeps your accounts and devices
  current" and "Builds and keeps your record".

### Where they are listed

The Skills page lists every skill, and Settings no longer has a page of
them. Under Virtues, the skills your assistant uses stay as cards. Below
the cards are the two groups from today's Settings page, as the same rows
that open in place, and then the fold "Runs only when asked".

- A row has no switch on it. The switch is inside the opened row, as
  today, and it asks before it turns anything off.
- The sentence about what needs you, and its button, is drawn at the top
  of the Virtues side when one of these needs you. When nothing does, the
  side opens with the cards.
- A program you set up yourself stays under Yours, as today, and is no
  longer listed a second time.
- The search field covers the rows as well as the cards.
- The number on the Virtues pill counts the cards and the rows, with one
  account as one.
- "Finished" becomes a fold at the bottom of each side: yours under Yours,
  the server's under Virtues.
- "Re-read folders" moves into the fold "For troubleshooting" that
  Settings, Your server already has.
- `/virtues/server-tasks` opens the Skills page on the Virtues side, at
  the groups. The row in Settings, Your server, a source's "All runs" and
  the Settings search entry open the same place.
- The sentence about your server's health counts every skill that needs
  you, yours included (`SystemInfoView.svelte`). Its button opens the side
  of the Skills page that holds the first one.
- On a phone the groups follow the cards in the same order.

### One skill's page

- It opens at `/skill/<name>`, as every skill will after
  [skill-views-plan.md](skill-views-plan.md). `/server-task/<name>` keeps
  opening, and the page corrects its own address.
- It stays one page with no switch, for the reason the code gives today: a
  second side would list the same runs again. The rule reads "runs a
  program and has no view" in place of the kind.
- Its path in the code is under Skills, which is what a feedback note sent
  from the page names.

### Turning one off

Nothing changes in when the app asks or in what it says. The question
keeps the sentence built from the skill's description, which already says
what stops in the skill's own words. A skill added later gets its question
without anything more being written.

### What the server sends

- `kind` stays in the answer with today's values, because the API only
  grows (`virtues-core/src/api_version.rs`) and an older build reads it.
- The new build never reads `kind`. It asks three facts the answer
  already has: whether the skill has a view, whether it runs a program
  (`command`) and whose it is (`origin`).
- Nothing is added to the API, so `API_VERSION` does not change for this
  plan.

### The stored names

- **Pins.** `/server-task/<name>` becomes `/skill/<name>` in the same pass
  at server start that rewrites `/site/<name>`
  (`skill_templates/former_ids.rs`).
- **Open tabs.** No pass. The page corrects its own address.
- **Inbox items.** The server writes `/skill/{id}`, which
  [skill-views-plan.md](skill-views-plan.md) already changes.
- No table, row or folder moves. A skill's file still says `run:`.

### What an older build shows

The API is unchanged, so an app that has not reloaded keeps its Server
tasks page and the word Task until it reloads, and everything on it works.
A skill pinned from an updated app looks unpinned on its own page there,
as in the other plan. A rollback leaves the same two things and deletes
nothing.

## Slices

They ship in the same release as
[skill-views-plan.md](skill-views-plan.md) and are built after its slices,
so the app's rules about what a skill is are rewritten once. Each is its
own commit and names what proves it.

1. **The web reads parts and not the kind.** One helper for "runs a
   program" beside the one for "has a view" from the other plan.
   `cameWithServer` loses its check on the kind, `serverTasks` and
   `groupServerTasks` in `lib/skills/standing.ts` ask "came with your
   server and runs a program", and the turn-off question's branch and
   `onePage` ask whether it runs a program. `nounOf` and the one reader
   of `kind`, `isServerTask`, go. Proof: `kind.test.ts`, `standing.test.ts` and
   `turnOff.test.ts`, each of which builds its rows with
   `kind: 'server_task'` today.
2. **The list moves to the Skills page.** The groups and the fold under
   Virtues, the sentence at the top, the Finished folds, Re-read folders in
   Settings. `ServerTasksPage.svelte` is deleted and `ServerTaskOpen.svelte`
   is renamed for what it is, a skill's row opened in place. Every link to
   the old page is moved in the same commit: the Settings sidebar row
   (`sidebar/modes.ts`), the search entry (`settings/index.ts`), the
   section in `SettingsView.svelte`, the row in `SystemInfoView.svelte`,
   `serverStatus.ts`, and the address written by hand in
   `SourceDetail.svelte`. Proof: `ServerTaskOpen.svelte.test.ts` under its
   new name, and the page seen with a connected account and with a run
   that failed.
3. **The words.** Every string in the table, the address word
   (`lib/skills/routes.ts`, `utils/iconHelpers.ts`, `tabs/registry.ts`),
   the path (`tabs/crumbs.ts`), and the `skill` tool's description, which
   has a size limit that a test checks
   (`tool_definitions_stay_inside_their_budgets`). The icon for an address
   (`kindGlyph` in `utils/iconHelpers.ts`) keeps reading `/site/` and
   `/server-task/`, since both keep opening. Proof: `routes.test.ts`,
   `crumbs.test.ts` and `iconHelpers.test.ts`.
4. **The server's side.** The pin rewrite and its test in
   `former_ids.rs`. `kind_of` and its test stay, since the API still sends
   the value.
5. **The manual**, after the release: the glossary's Task and Skill
   entries, and any page that sends a person to Server tasks.
6. **Other plans and records** that say server task:
   [skill-shape.md](../build/skill-shape.md), the
   [build README](../build/README.md), `skills/AUTHORING.md`,
   [settings-search-plan.md](settings-search-plan.md), and
   [skill-rename.md](../record/skill-rename.md) where it states the rule as
   current.

## Decided

The owner answered all four on 2026-12-13. His answer is quoted as he
picked it.

1. **Where the server's own skills are listed:** "Under Virtues, as rows".
   The choices he passed over were a third side on the Skills page's
   switch, a card for every one, and leaving the list in Settings under a
   new name.
2. **The row in Settings, Your server:** "Skills". It keeps its line,
   "What runs on its own, and how its last runs went.", and the count of
   the ones that need you.
3. **The question before one is turned off:** "Keep today's sentence". The
   choice he passed over was one written line for each of the 18.
4. **The release:** "Same release" as
   [skill-views-plan.md](skill-views-plan.md).

## The case against, and what reduces it

- **A backup is not a skill.** "Scheduled task" is the ordinary word for
  what a machine runs on a timer, and the owner chose "task" for that
  reason on 2026-11-21. To cover a backup, the glossary has to define a
  skill as something your server does the same way each time, which is
  wide enough to tell a newcomer little. What reduces it: a row leads with
  the skill's own sentence, such as "Keeps search working on meaning", and
  the noun is rarely printed.
- **It puts the pipeline beside the things people switch off.** That is
  the owner's worry of 2026-12-10. What reduces it: a row has no switch
  until it is opened, and the switch asks first.
- **The Virtues side gets long.** 15 cards today, then 13 rows, one more
  for each account, and a fold. What reduces it: cards come first, and
  rows are one line each.
- **The Settings page answered one question well.** "What does my server
  run, and is it working" had a page and an opening sentence. Now that
  answer is below the cards. What reduces it: the row in
  Settings, Your server stays and opens the list at the groups, and the
  sentence is drawn at the top when something needs you.
- **It is the second rename in a month.** These were Jobs until
  2026-11-21. Each rename costs saved links, manual pages and what people
  remember. What reduces it: both old addresses keep opening.
- **`kind` stays in the API with values nothing reads.** The API rule
  keeps it.

## What each persona gets

- **Narrative seeker:** "task" means one thing, a step that is theirs.
  The Skills page still opens on what their assistant can
  do, and the rows below say in plain sentences what keeps their record,
  such as the day's page being written.
- **Quantified self:** the syncs behind their sources are on the same page
  as their charts and trackers, and a sync that stopped is named at the
  top with the button that reconnects it. A source's own page still lists
  its runs.
- **Tech prosumer:** one page lists everything the server does, and "a
  skill is a folder" explains all of it.
- **Recovery:** nothing is counted or called late about the person. The
  sentence at the top is about a sync or a run, with its fix.
- **Data sovereign:** the list of what runs, when, and which hosts each
  run reached stays, one step from Settings, Your server. Turning one off
  still asks first.

## What this plan leaves alone

- Tasks in the Inbox.
- Sources and a source's own list of runs.
- What the programs do, how they run, the table they are rows of, and how
  a skill's file names its program.
- The line that says which hosts a run reached.
- The Skills door, its name and its Yours and Virtues switch.
