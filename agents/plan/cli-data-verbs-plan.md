# CLI data verbs

**Written 2026-10-01, decisions 2026-10-05.** Status: slices 1 to 4 are
built. Left: the test on a spare server, a run of `agent-key` through a real
sshd, and the manual page. Slice 5 moved to [mcp-plan.md](mcp-plan.md).

The `virtues` CLI has the record verbs the chat agent and the skill runner
have, so an agent the owner already uses (Claude Code, Codex) can work on
their server without the server building more authoring surface. Skills stay
as they are; see [record/applets.md](../record/applets.md).

## Decisions (2026-10-05)

- **CLI first, MCP as an adapter.** An agent with a shell runs
  `virtues query "…"` directly. `--help` costs no context until it is read,
  where an MCP tool list sits in every prompt. `virtues mcp` lists the same
  verbs for agents that cannot open a shell and never defines them a second
  time.
- **Every verb is a registry tool run through `ToolExecutor::execute`.** No
  verb gets its own SQL, role switch or validation. The CLI connects as the
  `virtues` service user, which owns every table, so a verb that went around
  the executor could read `credentials`. Arguments and help come from
  `virtues_registry::tools::ToolConfig`, and the allowlists are `CLI_TOOLS`
  and `CLI_WRITE_TOOLS` in `tools/mod.rs`.
- **An outside agent gets full read and write over the verbs.** A "lands
  disabled, enable in the app" step was rejected as poor UX: the owner is
  present in the agent's session and approves its commands there. That
  approval is the user-surface action record/applets.md requires. A skill
  authored in the server's own chat still waits on the Enable card.
- **The backstop is a spend cap.** A skill put through the CLI with a prompt
  gets `max_llm_cost_per_day = 1.00` when it sets none.
- **Nothing outside wakes anything on the server.** Skills are what the
  server runs by itself; an outside agent is how the owner builds and
  inspects while present.
- **Audit is server logs only.** Each console call logs one line with
  `audit = "console_tool"`, the tool, a hash of its arguments, the status and
  the agent key's name. No table and no activity list in the app.
- **Not exposed:** `shell`, `generate_image`,
  `web_search` (it spends the server's gateway money), `update_memory` and
  the narrative-identity tools, which write the owner's account of
  themselves.

## Verbs

`virtues query`, `search`, `schema`, `page new/get/edit`,
`skill ls/get/check/put/on/off/run` and `write`; `virtues <verb> --help` and
`cli/types.rs` describe each. `skill check` writes nothing. `skill run` is
exempt from count caps and still bound by spend. `write` reaches `skill_*`
schemas only. Output follows the `gh` shape: a table on a terminal, one
record per line when piped, the tool's own JSON with `--json`, data on stdout
and messages on stderr, a non-zero exit on failure.

## Reaching the server

The credential decides what an agent can reach, and the CLI's role drops
protect something only if the credential cannot go around the CLI.

| Way in | What the key can reach | Decision |
|---|---|---|
| Plain SSH | a full shell, so the agent can skip the CLI and the roles protect nothing | **no** |
| SSH key with a forced command | the data verbs and nothing else | **first, built** |
| iroh device key | the server's API as a paired device, away from home | **later** |
| An HTTP port with a token | an internet-facing listener | **rejected** |

The iroh way is partly there: an `agent` device kind exists and reaches only
`/api/mcp` (`middleware/auth.rs`, from [mcp-plan.md](mcp-plan.md)). A
`virtues` client on a laptop that speaks iroh is not built.

## Slices

1. **Read verbs.** Built in `cli/data.rs`. `ToolExecutor::without_warmup`
   skips the shell's Python package build. `page get` reads the saved page,
   so it can trail an open editor by the last save.
2. **`skill check`.** Built. It maps a folder to the tool's arguments,
   including the schema versions this server has not applied, joined in
   order so an `ALTER` dry-runs after its `CREATE`. It exits 1 on findings.
3. **Write verbs.** Built. They run in the server, because a page edit has
   to go through the live Yjs document, skill `setup` reloads the server's
   catalog, and a run dispatches through the server's runner; a write from
   another process lands behind all three, and an open page's next save
   puts the old text back. The CLI posts to
   `POST /api/console/tool/:tool` (`server/api/console.rs`) on the console
   socket ([local-access-plan.md](local-access-plan.md)), which takes only
   `CLI_WRITE_TOOLS`. A write needs the server running. No caller field on
   `ToolContext` was needed: the endpoint identifies the caller, and
   headless calls with no chat are not gated.
4. **`agent-key`.** Built in `cli/agent_key.rs`. The key goes to its own
   user, `virtues-agent`: `/bin/sh` because sshd runs a forced command
   through the user's shell, no sudo, no groups and no database role.
   `agent-exec` parses `SSH_ORIGINAL_COMMAND` and never executes it, allows
   only the data verbs, and sends every verb, reads included, to the console
   endpoint. A folder path is refused there, so `skill check -` and
   `skill put -` take JSON. Limits: reachable on the LAN or over Tailscale,
   and only on a server running sshd. Not yet run through a real sshd.
6. **A manual page** only when slice 3 is in a released server. Not found
   in `docs/`.

## The test still to run

On a spare server, Claude Code builds three typical skills using only the
verbs. **Success criterion, set before the run: it never needs a manifest
field the verbs cannot reach.** Every field it does need is listed, and that
list decides how big skills have to be, and whether data triggers and Persona
(`applets-next-plan.md`, removed 2026-12-01, in git history) are still
wanted.

## Open

- Whether the chat agent's own tool calls should go through the same verb
  layer, so there is one place a tool is defined, gated and logged.
- The default spend cap's value, and whether `max_runs_per_day` also gets
  one by default.
