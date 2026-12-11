# MCP: connections in, the box as a server

**Written 2026-10-26. Slices 1 to 4 are built; slices 5 and 6 are not started.**
Two directions over the Model Context Protocol. Inbound, the box connects to
other services' MCP servers and uses their tools: actions and live lookups,
with no ingest. Outbound, the box serves its own MCP endpoint, so agents the
owner already uses (Claude Desktop, Claude Code, Cursor, and later claude.ai
and ChatGPT) can work over their life. This plan replaced slice 5 of
[cli-data-verbs-plan.md](cli-data-verbs-plan.md).

## The three nouns

| Noun | What it is | Where it lives |
|---|---|---|
| **Tool** | A verb the model or a person can call. Native, or provided by a connection. | Native: `crates/virtues-registry/src/tools.rs`. Connection: listed from its MCP server at run time. |
| **Connection** | An account the box has a credential for, plus the tools it provides. | A `credentials` row of kind `connection` (migration 0066), keyed by the connection's short name, with the server's address in its metadata. |
| **Skill** | A skill folder ([build/skill-shape.md](../build/skill-shape.md)). It uses the tools its `allowed-tools` names. | `skills/` when shipped, the state root when authored. |

A view is a file in a skill's folder. A skill does not call another skill;
skills share data through tables.

## Part 1: the MCP client, tools only

Code: `virtues-core/src/tools/connection.rs`, `tools/connection_registry.rs`,
`server/api/connections.rs`, and the proxy's
`services/virtues-api/src/routes/connections.rs`.

- **No ingest.** A connection never syncs: MCP has no cursors, and change
  feeds are rarely implemented. It is not a `source`, so it does not count
  toward setup, stream health or the chat's list of sources.
- **Signing in.** OAuth 2.1 with PKCE as a public client, registered with
  each service by dynamic client registration. The box has no public URL, so
  the redirect goes to the proxy's `/connections/callback`, which keeps the
  code until the box claims it by `state` (`POST /connections/claim/{state}`).
  The PKCE verifier never leaves the box, so the proxy cannot redeem the code
  and never has a token. rmcp loads and refreshes the sealed row.
- **What the chat model sees.** One tool, `connection(name, task,
  confirmed)`, whose description lists each connected service in one line.
  It runs a worker loop on the `browse` pattern: only that connection's
  tools, named `<connection>__<tool>` and built from `tools/list`, on the
  Lite slot, with spend reported back to the turn. The chat's own tool list
  stays the same whatever is connected, so its cached prompt prefix does
  too. `ToolType::Mcp` in the registry is unused.
- **What asks** (the owner, 2026-10-27). Only what the server itself labels.
  The box acts on the MCP annotations `readOnlyHint` and `destructiveHint`
  and keeps no lists of tool names or words of its own for deletes, money or
  messages.
  - A tool labeled `destructiveHint: true` is left out of the worker's list
    and refused unless the chat called with `confirmed`, after the owner
    agreed in chat. The chat gets those tools by name in `held_back`, so it
    asks.
  - Every other tool runs without asking.
  - A call to a tool not labeled `readOnlyHint: true` is a write. Each write
    shows a receipt (`ConnectionReceiptCard`) built from the tool's title and
    the service's answer, never the model's wording, and is logged as
    `audit="connection_write"`.
  - A server that leaves out the labels gets no prompt on a delete and a
    receipt on every call.
- **Skills and connections.** A skill names a connection's tools in
  `allowed-tools`, by tool or by connection (`linear__*`). A run gets the
  ones its file names, of the connections the box has a sign-in for. There
  is no approval per skill: on 2026-10-28
  [archive/applet-shape.md](../archive/applet-shape.md) decided that a skill
  can do what chat can. `call_tool` refuses a tool the file does not name,
  and a destructive tool is never offered to a run, because no one is there
  to confirm it. A turn that `/name` starts gets the chat's `connection`
  tool only if the skill lists it.
- **Which servers.** Any server in the public MCP Registry that the box can
  connect with a sign-in alone: a streamable HTTP remote at a fixed address
  with no API key header. `FEATURED` in `connection_registry.rs` is Todoist
  and Linear, shown on the Sources page under "Tools your assistant can
  use". Any other address can be pasted. Anyone can publish to the registry,
  so the page tells the owner to connect only services they trust. The
  registry's Gmail and Calendar entries are third parties that would read
  the mail; the assistant's own mail and calendar tools are in
  [google-write-access-plan.md](google-write-access-plan.md).

## Part 2: the box as an MCP server

The box serves MCP over Streamable HTTP at `/api/mcp`
(`virtues-core/src/server/api/mcp.rs`), stateless, behind the auth extractor.
Each call runs through `ToolExecutor::execute` under `MCP_TOOLS` and
`mcp_allows` in `tools/mod.rs`, so the CLI, chat and MCP read one tool table.

- **Tier 1** (the owner's own machine): the CLI's reads and writes, and
  `skill` list, get, check, setup and run, because the owner is present in
  that agent's session.
- **Tier 2 and 3** (a lab's servers calling in): reads plus pages and tasks.
  No skill writes and no `sql_write`.
- **Never, at any tier:** `send_imessage`, `browse`, `shell`,
  `generate_image` or connection tools. An outside agent has the data, reads
  outside text and has its own ways out, and the box cannot apply the Rule
  of Two inside someone else's agent loop.

`sql_query` reads what `crates/virtues-registry/src/sql_catalog.rs` lists and
the login `virtues_view_reader` is granted. Skill views and gates use the
same login, so a table added for agents is readable there too.

### Tier 1: the Mac bridge

Built. Claude Desktop, Claude Code and Cursor launch local stdio MCP servers.
The Mac app's binary is one: `virtues mcp --name <name>` forwards each
request over iroh to `/api/mcp` (`crates/virtues-reach-client/src/mcp.rs`).
The bridge has its own key, paired as an `agent` device (migration 0064) from
Devices › Add device › An AI agent on this Mac (`AgentConnectModal.svelte`,
`connect_agent` in `apps/web/src-tauri/src/main.rs`). Each agent gets its
own name in the audit line and revocation with `virtues device rm`.
`middleware/auth.rs` answers an agent device 403 on every route but
`/api/mcp`.

An agent on another machine runs `ssh virtues-agent@<box> mcp`. The agent
key's forced command (`cli/agent_key.rs`) allows the `mcp` verb, and
`virtues mcp` (`cli/mcp.rs`) posts to the same route through the console
socket.

### Tier 2: remote, through our relay

Not built. claude.ai and ChatGPT call a connector from their own servers over
plain HTTPS and cannot run the iroh WASM loader. This tier needs the Funnel
from [publishing-plan.md](publishing-plan.md): an SNI router beside
iroh-relay forwards TLS for the box's hostname over iroh, and the box has the
certificate, so the relay forwards bytes it cannot decrypt. The lessons there
apply: the CA rate limit per registered domain, the Public Suffix List for a
shared domain, CAA bound to our ACME account, and CT monitoring as an alert.

The box is the OAuth authorization server for its own endpoint. The owner
approves a connector like a device flow: the authorize page shows a code, and
the owner confirms it in the Virtues app, which is already a device. The box
has no passwords for a stranger's browser to type.

The access tokens are a new credential class in `middleware/auth.rs`. Each
opens only `/api/mcp` under the tier 2 allowlist, never authenticates as a
device, and can be revoked on its own. Rewrite that module's "no fourth
class" paragraph in the same change.

### Tier 3: the owner's own HTTPS

Not built. A "public URL" setting for an owner who runs their own tunnel or
domain, with the same endpoint and tokens as tier 2. The tunnel decides who
else sees plaintext: Tailscale Funnel terminates TLS on the owner's machine,
and Cloudflare Tunnel terminates at Cloudflare. The manual says which.

### Where the data goes

Whatever a connected agent reads reaches that agent's lab under the owner's
account terms, without the zero-retention terms the chat's gateway enforces
(`agents/build/privacy-boundary.md`). The connect sheet does not say so, and
the manual page waits until the agent key and `virtues mcp` are in a stable
release.

Some sources' terms forbid this. Strava's API policy bars third-party MCP
servers, and Oura's agreement bars passing its data to any AI model. The
plan is a flag on the source entry that drops `sql_query` under `/api/mcp`
to a role with no grants on those tables. It is not built: every table the
catalog lists is readable over `/api/mcp` today.

## Slices

1. **`/api/mcp` and `MCP_TOOLS`.** Built 2026-10-26 on rmcp 3.8, which
   serves the 2026-07-28 spec and the older handshake. Calls run with
   `console: true`, so a skill run is a manual run. A request carrying any
   `Origin` is refused, which keeps browser pages off the route.
2. **The Mac bridge and `virtues mcp`.** Built 2026-10-26. Run on a real box
   on 2026-11-21 over SSH with the key line set to `restrict` and the forced
   command. Not checked: the sheet inside a built Mac app, and Claude Code
   building a skill through the bridge away from home.
3. **One MCP connection: Linear** (the owner's pick, 2026-10-26). Built, then
   widened to any registry server or pasted address. Routes: `GET
   /api/connections`, `POST /api/connections/connect {registry | url}`,
   `DELETE /api/connections/:id`. Run live on 2026-10-27 for a read question
   and, with the owner's OK, one test comment. Not run on a phone: the
   sign-in sheet (`SignInSheet.swift`), and whether a source's return to
   `:7117` loads inside it. Left: servers that take an API key in a header.
4. **Connections in skills.** Built. Not run against a real service from a
   skill.
5. **Tier 2**, as described above, with the terms flag. Tier 3's setting
   follows from it.
6. **MCP Apps.** Make a skill's `view.html` speak the MCP Apps protocol, so
   a view renders inside Claude or ChatGPT and a connection's MCP App
   renders in our chat. Do it when the view bridge next changes.

## Traps found in the live runs

- **Linear labels 29 tools `destructiveHint`,** every `save_*` among them,
  so every Linear write waits for the owner.
- **The Lite worker filled every optional field** of a write, with empty
  strings and an enum value the service rejects. Optional top-level
  properties are shown to the worker as also taking `null`, and the box
  drops optional ones left `null` or empty before the call.
- **A write's answer may carry no link and no item name.** The receipt's item
  comes only from the answer itself or a nested object with its own
  `identifier`, else the written `body`.
- **GitHub, Figma and Zoom refuse dynamic registration.** They stay off the
  featured list until a Client ID Metadata Document is hosted on virtues.com.
- **A loopback redirect fails on a phone.** Safari cannot load the app's
  `127.0.0.1:7117` while the app is open behind it.
- **Release order.** A change to the proxy's connection routes needs the
  virtues-api deploy before the box release.

## Not in this plan

Ingest over MCP, and sending mail or creating events with an undo window,
which needs its own plan.

## Open

- Whether chat's own tool calls go through the same allowlist layer, now
  that three callers share one table.
- Whether the Lite slot is reliable enough for writes. If it is not, the
  worker moves to the Standard slot.
