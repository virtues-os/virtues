# virtues

## Who Virtues is for — read this before any product decision

Every product decision is made for five people, defined in
[`agents/build/personas.md`](agents/build/personas.md):

| Tier | Persona | What they want |
|---|---|---|
| Primary | Narrative seeker | "I want answers about my life written with care, in words." |
| Primary | Quantified self | "I want charts and numbers from my own data, right in the reply." |
| Secondary | Tech prosumer | "I want to find something new and beautifully polished before anyone else, with features worth showing off and posting about." |
| Tertiary | Recovery | "I want a chat that remembers my progress and setbacks, and helps me understand what drives them. Streaks and games don't help me." |
| Tertiary | Data sovereign | "I want my data on my own server, and to find out exactly what leaves it when I look." |

Before you change anything a person sees or reads (UI, copy, a reply's
shape, a prompt, a default, an empty state, the manual), say which persona
it serves and check it against the rest:

- The two primaries set the default. A change that helps a lower tier must
  not make the default worse for either primary.
- Recovery is weighed like the other lower tiers and does not veto a
  feature by itself. Counts and social features are fine. Leave out
  pressure that lands as guilt on someone in recovery: a streak you can
  break, a nag about a lapse ("you haven't posted in a while"), an overdue
  alarm.
- Don't mark work as on or off your server anywhere a person looks: no
  cloud marks, no "off your server" labels, no lanes. The marks worried
  people and nobody used them. Where data goes is written down in the
  manual and in `agents/build/privacy-boundary.md`.
- When you report a design or review one, name what each persona gets from
  it, primaries first.

Don't add, rename or re-tier personas without the owner.

## Branching — read this before any git command

**Several agents work in this one checkout at the same time.** That is the whole
reason this section exists. A checkout has exactly one HEAD, one index, one
stash, and one working tree, and all of them are shared. A git command that is
harmless when one human runs it can destroy another agent's work here.

Worktrees are **not** used (one `make dev` serves everyone, and a stray worktree
has already been swept into someone's commit). So agents are not isolated from
each other, and the rules below are what keep their work apart.

### The three branches

| Branch | Moves when | Who writes |
|---|---|---|
| **`wave`** | constantly | every agent — this is where you work |
| **`staging`** | when a slice of `wave` is green | merges only, via PR |
| **`main`** | when a release ships | merges only |

`wave` is permanent. It is **not** deleted after merging — it merges into
`staging` repeatedly through successive PRs, and work continues on it. That
keeps each PR a reviewable slice without anyone ever switching branches.

`main` only moves on release and is routinely far behind `staging`. Never
branch from it.

> **Stable releases exist — check, don't assume.** The version line was reset
> to 0.1.0 on 2026-08-18 (v0.1.0/0.2.0/0.3.0 were deleted), and the line has
> been shipping since: `v0.1.3` on 2026-08-24, `v0.1.4` on 2026-08-25, with
> `v0.1.5-staging.N` prereleases in flight. `virtues.com/sh` serves the stable
> channel; `sh-pre` serves the prerelease one.
>
> This note said "no stable release exists" for days after that stopped being
> true, and an agent copied the claim into a user-facing docs page. **Any
> statement here about what is released is always out of date** — read it
> off the repo instead:
>
> ```sh
> gh release list --limit 5
> ```
>
> Beware `releases/latest`: this repo publishes several lines (box `vX.Y.Z`,
> `mac-vX.Y.Z`, `win-edge`) into one list, so "latest" is whichever GitHub
> flagged, not necessarily the box's.

Why `wave` exists rather than working on `staging` directly: `staging.N`
prereleases cut from `staging`, and real boxes install them with
`virtues update --pre`. Half-finished work must not land there.

### Commands that destroy other agents' work

| Command | What it does to everyone else |
|---|---|
| `git switch` / `checkout <branch>` | moves the floor under every running agent |
| `git add -A` / `git add .` / `commit -a` | stages **everyone's** in-flight edits into your commit |
| `git stash` | pockets everyone's uncommitted work, repo-wide |
| `git restore` / `checkout -- <path>` | destroys another agent's edits, unrecoverably |
| `git reset --hard`, `git clean -fd` | same, wholesale |
| `git rebase`, `git push --force` | rewrites history others have built on |

These are hard rules, not guidance. If you believe you need one, **stop and ask
the human.** All of them have already caused a real loss in this repo.

To abandon your own work, do not stash — either leave the files alone or commit
them to `wave` and revert later. Commits are cheap; the stash is shared.

### Committing

Stage explicit paths, then commit with an explicit pathspec:

```sh
make commit MSG="fix(skills): the thing" FILES="path/one.rs path/two.rs"
```

`make commit` takes a lock and does the safe thing. If you commit by hand, the
pathspec after `--` is what makes it safe:

```sh
git add <your paths> && git commit -m "..." -- <your paths>
```

With a pathspec, `git commit` **ignores the index entirely** and commits only
those paths — so another agent's concurrently staged work cannot ride along.
Without it, whoever commits first takes everyone's staged changes. This has
already happened: a privacy-claim correction shipped inside a commit titled
"rename the HTTP surface."

Other rules that follow from a shared tree:

- **Check `git status` before editing.** If a file is already modified and you
  did not modify it, another agent is in it — pick something else or ask.
- **The commit message must describe everything in the commit**, not just the
  part you meant. With agents interleaving, `git log` is the only per-topic
  navigation anyone has.
- **Claim a migration number before writing the SQL** (`make migration
  NAME=add_foo`). The procedure, and the three traps that have each cost a box,
  are in `.claude/rules/migrations.md`, which loads when you open anything under
  `virtues-core/migrations/`.
- **Claim verification modestly.** A green `cargo check` on a shared tree may
  reflect another agent's half-finished edits.
- **Never cut a ratchet baseline from this checkout.** A baseline is a claim
  about *committed* content, so it can only be measured against committed
  content. Measured here it records whatever every agent happens to have open,
  and CI — which reads the commit — then fails forever on something nobody can
  see locally. Cut it in a scratch clone instead, which costs seconds:

  ```sh
  git clone --local -b wave . /tmp/baseline-check   # then run the tool there
  ```

  Both halves of that have already cost a release. On 2026-09-21 a
  `design-lint.sh --update-baseline` run in this tree **raised** five counts by
  sweeping in other agents' uncommitted edits. Another baseline recorded a
  count of zero while an uncommitted fix sat in the working tree. The string
  was still committed, so every CI run afterwards failed on a line that looked
  clean to everyone here. It applies to every ratchet, `check-swallowed-queries.sh`
  and `design-lint.sh` today, and to `check-manual.py` or the arch lint the moment either grows one.

### Merging `wave` into `staging`

From `wave`, when a slice is green: open a PR to `staging`. Never delete
`wave` afterward — keep committing to it.

**Batch slices; don't open a PR per change.** Pushing to `wave` is free — CI
only fires on pull requests and on `main`/`staging` pushes, so agents can commit
all day at no cost. Each PR, by contrast, costs a full Rust build plus a
Postgres service on a paid runner, and then costs it *again* when the merge
lands on `staging`. One PR at the end of a wave of work, not one per commit.
Docs-only changes are exempt (`paths-ignore` in `ci.yml`) — do not add
compiled paths to that list.

If `staging` moves independently (a hotfix, another machine), reconcile from
`wave` without switching:

```sh
git fetch origin && git merge origin/staging
```

**Hotfixes to released code** branch from the release tag (once one exists —
see above), not from `main` — the tag stays correct after `main` moves. Merge the fix to both
`main` and `staging`. This is the one case that leaves `wave`, and it needs the
human.

> **Naming:** `edge` is a release-channel identifier (a git *tag*, and an alias
> users type for the prerelease channel — see `cli/channel.rs`). Never name a
> branch `edge`; the tag/branch ambiguity breaks ref resolution.

## Builds

The virtues repos share one cargo target directory, set by `.cargo/config.toml`
at each repo root (untracked, listed in `.git/info/exclude`):

```
~/.cargo/shared-target
```

So **there is no `./target` in this repo** — build output lives at the path
above. It is shared across the virtues repos so that `target/` (~67GB when it
sprawls) is not duplicated per checkout. Cargo finds the config by walking up
from the working directory.

Because every workspace links into that one directory, **a binary name must be
unique across all of them.** Two bins with one name overwrite each other's
`debug/<name>`, and cargo restores the right one only on its next build of that
package — anything that execs the path in between runs the wrong program. The
Mac app's bin is `virtues-app` for this reason.

The app still ships as `virtues`. `tauri build` renames the binary to
`mainBinaryName` inside the target dir, and without `--target` that is the
server's own `debug/virtues` or `release/virtues`. So the base
`tauri.conf.json` does not set it. The Mac release passes
`--config src-tauri/tauri.macos-release.conf.json` (in `release-mac.yml` and
`tools/build-mac-app.sh`). Linux, Windows and iOS set it in their platform
files, which only their own builds merge.

Do not move this setting to `~/.cargo/config.toml`. Other unrelated Rust
projects live on this machine, and `cargo clean` in any of them deletes the
whole shared target directory.

Checks:

```sh
cargo check --workspace     # Rust
cd apps/web && pnpm check   # Svelte
cargo test -p virtues --lib # the crate is `virtues`, not `virtues-core`
```

**When the Rust suite fails a different random test on every run, or Postgres
refuses a permission you thought you had**, it is almost never your change —
read the `postgres-dev` skill. It holds the Postgres.app app-permission gate
that rejects passwordless loopback connections under `#[sqlx::test]`
parallelism, the `pg_hba.conf` fix that removes the condition rather than
working around it, and the two consequences of `virtues` not being a superuser.

**One `make dev` serves every agent** — do not start a second one, and do not
kill the running one. `cargo check` will *block* on the shared target-dir lock
while `make dev` holds it. That is contention, not a hang; wait it out.

## Where writing goes

Two roots, split by who reads them. Put a document in the wrong one and it
either rots unread or gets published to strangers. Only `docs/` publishes; the
repo is public, so `agents/` is readable on GitHub all the same.

| Path | For |
|---|---|
| `docs/` | people **running** a box — the manual, published at `virtues.com/docs` |
| `agents/build/` | whoever is **building** — contracts, vocabularies, style, our runbooks |
| `agents/record/` | what happened: audits, measured findings, design records of shipped work |
| `agents/plan/` | designs for things being built |
| `agents/archive/` | superseded, kept for the reasoning |

Two questions place anything: **am I describing or prescribing?** and **will
this stop being true when we ship?** Describing + permanent is a record;
prescribing + permanent is build; prescribing + temporary is a plan. There is
no fourth genre — a description of something temporary is just a record of it.

Business material does not go in this repo at all: strategy, positioning,
pricing, competitors, fundraising, marketing and website plans, roadmap
thinking, partner talks, and the owner's decisions about direction. That lives
in the private `virtues-os/virtues-wiki` repo (`~/Documents/GitHub/virtues-wiki`),
which has its own `CLAUDE.md`. Nothing here links to it or quotes it.

The rules that stop it from growing back into the unreadable 63-file pile it
replaced:

- **Delete a plan when the thing ships.** What survives is a record and a
  manual page, never a plan describing an intention that is now a fact. Nothing
  ever left the old `docs/`, which is exactly why it grew unreadable.
- **Every doc is listed** in its directory's README and every relative link
  resolves; `tools/check-manual.py` enforces both. Moving a doc between
  directories means sweeping its citations, including code comments
  (`git grep <name>`).
- **Write against the code, never against another doc.** On 2026-08-28 three
  audits found docs here wrong in ways that had already reached a user-facing
  page — a config path that does not exist on a real box, SQL against a dropped
  column, a relay privacy claim that was never true.
- **The manual claims only what ships.** It publishes from `main`, so a page
  cannot describe a command no released box has. Prose describes shape
  (`vX.Y.Z`); concrete versions belong in code fences. Enforced by the lint.

## Conventions

- The product's words are defined in
  [`agents/build/ontology.md`](agents/build/ontology.md). Read its first
  section, "The primitives in one screen", before you name anything in UI
  copy, a prompt, a doc or new code. Where a name in the code differs from
  the word, that page says so.
- Authored skills (chat/AI-created) are per-box runtime state and live in the
  **state root**, never in `skills/`: `/var/lib/virtues/skills` on a box,
  `data/skills/` in a dev checkout. `skills/` is shipped, read-only package
  data that the installer replaces wholesale. Both state paths are gitignored
  and must not be committed.
- Model selection goes through the slot system and registry — no model-id
  literals in code.

### One way to do a thing

Cruft here has come from two habits. A 2026-09-27 audit found both across
the server, the chat handler, the agent loop, the chat view, the installer
and the web API client.

- **A better way replaces the old way in the same change.** When you add a
  helper, type or pattern that supersedes existing code, move the existing
  callers onto it in that commit. If that cannot happen in one change, leave a
  dated `TODO(YYYY-MM-DD): migrate <what>` at the old code. Half-finished
  migrations are what left 89 raw `fetch` calls beside `client.ts`'s own
  `request()`, installer steps bypassing `systemctl()`, and three different
  error-to-status mappings in the server.
- **Before writing it, look for it.** Grep for an existing helper before
  adding a second one. Five copies of "decode chat rows into messages" did
  not start out as a decision.
- **Delete, don't disable.** Code that is commented out, kept "for later", or
  unreachable goes. Git keeps it.
- **Comments state the current reason; the history goes in the commit
  message.** Write why the code is the way it is now. "This used to…",
  "was removed in…", and notes about deleted routes or fields belong in git.
  Keep a comment about something removed only when it stops someone
  re-adding it, and then keep it to a few lines. A comment that has become
  false is a bug: fix it when you notice it.

### Writing style

These rules cover every piece of prose in the repo: UI strings, the manual,
`agents/`, model prompts, code comments, commit messages, and agent memory.

- Write plain, direct English, the way an engineer explains work to a peer.
  Use complete sentences in subject-verb-object order.
- Don't write aphorisms or "X, not Y" / "not X but Y" contrasts for effect.
  State what the thing does. A literal factual contrast is fine.
- Don't use courtroom or ceremonial words for ordinary software: verdict,
  testify, witness, covenant, doctrine, law, vows, "by construction" (say "by
  design"), "on the record". A test fails; it doesn't "decline".
- Headings are literal titles ("Why the vector test failed"), not clipped
  fragments ("The thesis", "One word, many worlds").
- Explain a method once. Don't praise the project's own honesty or rigor
  ("honest", "deliberately", "to be precise").
- Don't use "salient", "register" (for tone), "the bet is", "reads more like
  X than Y", or "held" (for stored data).
- "The record" never acts. Name the real actor: you, your server, the wiki
  editor, the day-summary job.
- UI strings also use sentence case, second person, sentences under about 25
  words, and hyphens or periods instead of em dashes. An error says what
  happened and how to fix it.

### Never commit real personal data

No real names, phone numbers, addresses, emails, employers, account numbers, or
coordinates — in code, comments, docs, tests, seeds, or **commit messages**. Use
the reserved fictional block the repo already uses: `+1512555xxxx`,
`@example.com`, names like `Nick` and `David Okafor`.

This leaks twice: the repo is public, and code context reaches model providers
at runtime. A real detail also spreads once it lands: from a doc comment into a
test constant, fixture data and a commit subject line, where no file edit can
reach it.

**The repo carries no demo data, and fixtures are invented.** The owner's real record
lives in local databases on the owner's Mac (`virtues_real`, `boxcopy`) and on
real boxes. Never copy a row, a message, a transcript line, a coordinate or a
number out of any of them into a tracked file, not even "just as a sample".
No commit, comment or doc may claim the owner consented to real data in the
repo. Taking real data back out after a push means rewriting history, and every
existing clone and fork keeps the old copy.

Examples, fixtures, seeds, prompts and docs quote only invented text, and
never "based on a real day": `.claude/rules/fixtures.md` holds the rules and
loads when you open one.

No tool checks this for you. Before committing, read your own diff for
anything that came from a real life, including commit messages and anything
paraphrased: a reworded detail is still real, and no pattern matcher catches it.

Write the FAILURE CLASS, not the incident. A comment that explains a real bug
keeps all of its value when it names the kind of failure instead of the person,
place or day it happened to.

### Rules that load when they apply

Three sets of rules used to live here and now load only when you open a file
they govern (`.claude/rules/`, `paths:` frontmatter). They are just as
mandatory as this file. They load conditionally because a conditional rule in
an always-loaded file tends to get ignored:

| Rule | Loads when you touch | What it governs |
|---|---|---|
| `columns.md` | `*.sql`, Rust under `virtues-core/` | the rule against seven names for one thing, and the sweep a rename needs because `sqlx::query` is untyped |
| `query-errors.md` | any `*.rs` | why `.ok()` on a `fetch_*` turns a broken query into a plausible number |
| `migrations.md` | `virtues-core/migrations/**` | claiming a number, the pre-squash citations, and the `.sql.pending` rename that has to happen |
| `personas.md` | `apps/*/src/**`, `docs/**`, prompts, `skills/**/SKILL.md` | the five checks a user-facing change answers against the personas |

If you are editing one of those files, assume the rule is already in front of
you. If you are reasoning about them from elsewhere, go read it.
