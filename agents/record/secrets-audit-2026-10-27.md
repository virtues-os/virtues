# Secrets and passwords audit, 2026-10-27

This audit covered everything on and around the server that stores, moves or
reveals a secret: the `credentials` table and its crypto, source sign-ins and
OAuth, skills (called applets then), what the chat model can reach, the HTTP
surface with the Keys and Passwords pages, backup and restore, and secrets
outside the table. It followed slices 1–5 of the secrets plan
([plan/secrets-plan.md](../plan/secrets-plan.md)).

**Method.** Seven readers each mapped one subsystem from the code, and a
critic looked for files nobody had read. Each of the 146 candidate findings
got two checks: one reader opened the cited code and tried to refute it, and
a second traced an attacker step by step to the harm and set the severity.
110 survived (1 critical, 13 high, 38 medium, 58 low or info) and 36 were
dropped. The code read was `wave` between `f74266d3f` and `9128b0024`.
Nothing ran on a server.

Taken as given: one table, one key in `virtues.env`, simplicity before
security, passwords kept on the server, no browser extension, a model never
sees a value, and a skill runs with the owner's authority.

## The causes behind most findings

1. **The Mac app's loopback port is the owner.** The app's reach plugin
   listens on `127.0.0.1:7117` and copies every connection onto the Mac's own
   iroh connection, so the server sees the Mac's device key. Nothing checked
   who opened the port or what `Host` it named. Four actors could reach it:
   the chat model through the Browser pane, a web page through DNS rebinding,
   any `*.virtues` origin, and any other process on the Mac. A message
   attachment served inline as HTML at the server's origin was a fifth way
   in. The Passwords page turned "can act as the owner" into "can read every
   saved password and key".
2. **"A model never sees a value" was enforced at each source separately.**
   Four sources missed it: Browser pane snapshots carried field values, the
   pane could open the loopback port, the sudo shell inherited the server's
   environment (so `env` printed the encryption key), and skill output went
   into a prompt. Model SQL was a fifth: it dropped to a restricted role with
   `SET LOCAL ROLE`, which SQL inside the transaction can undo.
3. **Plaintext copies outlived their purpose.** A backup staged its
   `pg_dump` on the backup drive, restore unpacked `virtues.env` beside the
   archive, and an interrupt left both. Skill run files stayed after a crash.
4. **The credential lifecycle left silent gaps.** A revoked grant never asked
   for a reconnect, Reconnect made a second row, revoking kept the
   ciphertext, linking reported Ready without the key, and one unreadable row
   failed the whole Passwords list. Each shows up for the two primary
   personas as an unexplained hole in a reply or a chart.

Confirmed sound, and still so in the code: sealing is AES-256-GCM through
`ring` with a fresh random nonce per seal
(`crates/virtues-helpers/src/crypto/mod.rs`), the restricted database logins
have no privilege on `credentials`, and the skill egress proxy refuses the
server's own addresses (`egress/mod.rs`).

## Status of the now tier

The now tier is what the ranker put before the next release. "Fixed in" is
from 2026-10-28. The last column was checked against the code on 2026-12-01,
without running a server or an app.

| Now-tier item | Fixed in | Open on 2026-12-01 |
|---|---|---|
| The Browser pane refuses loopback, private and `.local` hosts | `2a3ebeeef` | |
| Snapshots blank password, one-time-code and card fields | `2a3ebeeef` | |
| The server refuses a `Host` it does not serve (421) | `9705ab8c5`, `078b0ad55` | |
| `.virtues` origins | `9705ab8c5` | The arm was removed: `origin_is_ours` refuses them all. |
| Attachments get a sandbox CSP and download unless they are images, audio or video | `9705ab8c5` | A Drive download with `?disposition=inline` serves the stored type inline with no sandbox CSP (`server/api/drive.rs`). The chat file handler writes the CSP as its own literal and should use `inline_type` and `STORED_FILE_CSP` (`server/api/chat.rs`). |
| Reveal routes get `no-store`, an audit row and the owner proof | `9705ab8c5`, `0f5feff2b` | |
| The Mac keeps its seed in the Keychain | `2a3ebeeef`, `7a3054101` | Windows, Linux and Android keep the seed in `box.json`, and so does a Mac whose Keychain refused the move (`plugins/reach/src/store.rs`). The move is one way: an older Mac build shows the server as unreachable until the owner forgets it and pairs again. |
| Reveal, enroll and pairing need the owner proof | `0f5feff2b`, `7a3054101` | The list has grown since; `api/owner_proof.rs` names every route. |
| Sudo starts from a clean environment, and `--init-key` asks | `37c526afa`, `f6e541881` | Sudo mode is now the admin skill. |
| The copy says what sudo can reach | `d053b6e61` | It is the admin skill's description. |
| Backups and restores stage on the server and clean up after an interrupt | `10fe384cf`, `f6e541881` | Closed since: restore refuses a link in its stage. |
| Runtime secret files move to `/run` | open | Run files stay in `<data dir>/skill-env`. `RunFile::sweep_once` removes leftovers at the first skill run of each server process, so a file a crash left stays until then. |
| One list of per-server secret files | `aaf3d7b9f`, `f6e541881` | `box_files::all`, read by `virtues reset`. |
| One resolver for `virtues.env` | `10fe384cf` | Closed since: skills load it through `box_env`. |
| A key check before sealing or reporting a restore | `10fe384cf`, `f6e541881` | Restore fails when the key opens no row. At server start `secrets::check_key_at_start` only logs and shows attention, so a server with the wrong key still seals new secrets under it. |
| The Passwords list marks an unreadable row | `78aba6abc` | |
| Revoking a source or clearing the AI key wipes its ciphertext | `78aba6abc`, `955df8b38` | |
| A revoked grant becomes `reauth_required`, and Reconnect repairs the row it was pressed on | `a96faee9d`, `55bbefa72`, `955df8b38` | |
| Linking reports Ready only when the server has the key | `78aba6abc` | |
| Model SQL fails closed on an installed server | `5b5c5f4b6` | A skill's schema SQL still runs on the main pool as the server's role (`tools/skill_schema.rs`). `2d24fd854` narrowed what it accepts. |
| Installs set up the restricted logins | `5b5c5f4b6`, `10fe384cf`, `f6e541881` | The `db-logins` repair. |
| A test pins the grants on `credentials` | `5b5c5f4b6` | `neither_login_has_a_privilege_on_secret_tables`. |
| Plan, runbook and stale comments rewritten; dead credential code and the Keys count removed | `95eb83553`, `0f5feff2b`, `f6e541881`, `9ebd715ef`, `78aba6abc` | |

## What the owner decided, 2026-10-27

The rules that follow are in [plan/secrets-plan.md](../plan/secrets-plan.md),
under "Who can read what".

1. **Sudo mode is a stated exception.** It can reach every secret, and its
   copy says so when the owner turns it on. The shell starts from a clean
   environment. `virtues backup --init-key` prints a recovery key, so it asks
   first, the way deletes do. Reads never ask.
2. **Port 7117: the owner left the design open, as long as it is not
   over-engineered.** The chosen design:
   - The server refuses `Host` names it does not serve.
   - The Browser pane refuses loopback, private and `.local` hosts.
   - Message attachments are served sandboxed, as downloads.
   - Four routes need a fresh owner proof: revealing a password, revealing a
     key, enrolling a device and minting a pair code. The server issues a
     one-time nonce, the app signs it natively with the device's iroh key
     (`crates/virtues-reach-client/src/owner.rs`), and the request carries
     the signature. The server's own console is exempt. Since then the
     console is a Unix socket, and a TCP request from loopback is not exempt
     (`console_socket.rs`).
   - The device seed moves from `box.json` into the Keychain.

   A token on every connection was rejected: it would change every request,
   and `<img>`, media and socket URLs would have to carry it. The accepted
   gap: another process on the Mac can still act as the owner on every route
   the proof does not cover.
3. **Keys are allowed per skill.** Reversed on 2026-10-28, before it was
   built: the owner dropped every per-skill permission, host approvals
   included, so a skill gets the keys it declares
   ([archive/applet-shape.md](../archive/applet-shape.md)).
4. **`virtues sudo` is removed** (decided later the same day). The actions it
   gated, changing the AI key and importing a package, take the owner proof
   instead. A rebinding page or another local process cannot pass that check,
   and the step on the server goes away. The package import left the app on
   2026-10-28, so of the two only the AI key change takes the proof now.

## Open outside the now tier

Confirmed in the code on 2026-12-01:

- **The server's own keys are `source` rows.** The Virtues API key and the
  AI key (`__byo_ai_key__`) are stored like a connected source, and
  hand-kept exclusions hide them from source lists
  (`virtues_api/renew.rs`, `api/credentials.rs`).
- **Every shipped skill loads `virtues.env`.** `init_tracing` in
  `skills/src/lib.rs` reads the env file, so a shipped skill has the
  encryption key whether or not the runner's provenance gate passes it.
- **Many modules run their own SQL on `secrets_ciphertext`.** One module
  owning every statement on `credentials`, enforced by the arch lint, is not
  built.
- **The server mints the backup recovery key** (`init_key` in
  `cli/backup.rs`). A recovery kit minted on the owner's device, so the
  server never has the key, is not built.
- **A copied password stays on the clipboard** (`PasswordsView.svelte` uses
  `navigator.clipboard.writeText`).

The audit also ranked these, and they were not checked again: a lapsed
sign-in that explains the gap it leaves in coverage and charts, a sealed
field in a reply that takes a key and returns only "set" to the model,
filling a saved login in the Mac pane, one names-only list of every secret
and where it goes, one scrubber where text enters a model (a backstop, never
described as a boundary), binding OAuth and Plaid grants to the server that
started them, password imports parsed in memory, associated data and a key id
on each sealed value, revoking a grant at the provider on disconnect, and
Touch ID before reveal.

Rejected:

- The server generates the backup identity and hands it out once. The server
  would have the recovery key, if only briefly.
- A `request_key` tool that pauses the turn on an approval card. The owner
  has ruled out new approval cards, and the sealed field gives the same
  guarantee.

## What each persona gets

- **Narrative seeker and quantified self:** the lifecycle fixes. A lapsed
  grant used to leave a silent hole in a day article or a chart.
- **Tech prosumer:** a password manager on their own server that stands up
  to inspection.
- **Recovery:** nothing counts or scores. The Keys header count is gone, and
  any breach or reuse check shows per-row notes only.
- **Data sovereign:** an audit row for every reveal, and the egress proxy's
  host list.

## Findings dropped, so they are not raised again

- **Empty associated data on the AEAD.** True, but every principal that can
  write `credentials` already has the key or is root.
- **Login sites and account ids in plaintext columns.** An HMAC of the origin
  would use a key that sits beside the dump, and the same identities are
  already in the `data_*` tables. A dump shows each login's site and label.
