# Local access to the server: plan

**Status:** Built 2026-11-16 and merged to staging. This plan has no record
of a run on a real server. Decision 1 is made (2026-11-16); 2 and 3 are open.

## What was wrong

The server treated any process on its own machine as the owner: a request
from `127.0.0.1` authenticated as `local-console`. That opened
`/ws/terminal`, a shell as the service user with passwordless sudo on Linux,
and `/api/pair/mint`, so a local process could add a device that stays
paired. The rule was written for hardware Virtues sold. On a machine a person
installed Virtues on, another login, a container with host networking, or
any service that can be made to fetch a loopback URL can open that
connection.

Two alternatives were turned down. Looking up the uid behind a loopback TCP
connection is racy and Linux-only. Requiring the owner proof on the dangerous
routes leaves every read of the person's data open to any local process, and
the CLI has no device key to sign with.

## What is built

The header of `virtues-core/src/console_socket.rs` is the description. The
points a builder needs:

- Only a request on the Unix socket can be `local-console`. A loopback TCP
  request needs a paired device, except on a developer's stack
  (`ENVIRONMENT=dev`).
- The server reads the caller's uid. Root, the service user and members of
  `virtues-console` are the owner. `virtues-agent` reaches only the console
  door, skill enable and `/api/mcp` (`agent_may`).
- The socket is mode 0666, because the uid check is the boundary.
- On Linux the socket's folder comes from a tmpfiles rule, because upgrades
  never rewrite the service unit, so `RuntimeDirectory=` would not reach
  existing servers.
- The `console-socket` system repair creates the group and adds the login
  that ran the installer or the upgrade through sudo.
- A browser as the owner over SSH forwards the socket
  (`docs/operate/reach.md`). The `ssh -L 8000:localhost:8000` the installer
  prints stays, because pairing needs the code and no console.

## What is left

- Run it on a real Linux server: a fresh install, an upgrade from a release
  without it, the data verbs as the installing login and through an agent
  key, `virtues mcp`, and a browser over SSH.
- A Windows server would check the pipe's client token.

## Decisions for the owner

1. **Decided 2026-11-16: keep the browser over SSH.** Asked "Keep the
   browser-over-SSH path, limited to your own login?", the owner answered
   "Yes, keep it".
2. **Open: who joins `virtues-console`.** Built as the recommended pick, the
   login that ran the installer or the upgrade. The alternative is a list
   that `virtues console add <user>` keeps.
3. **Open: the terminal's passwordless sudo.** Only an owner reaches the
   terminal now, so it can stay. Narrowing it is separate work.

## Not in this plan

- `compute_setup_state` counting `local-console` as claimed
  (`api/box_status.rs`).
- The data folder's mode on Linux. The installer creates it through `useradd`
  and sets no mode, so whether another login can read the lake depends on the
  distro's `HOME_MODE`. Check it, and set 0700 with a system repair if
  needed.
