# Secrets plan

Written 2026-10-25, revised 2026-10-28. Status: slices 1 to 5 and the server
and page halves of slice 6 are built, with the fixes for the 2026-10-27
audit's now tier, and all of it is merged to staging. The Mac pane's half of
slice 6 and slice 7 are not built. The audit's "Status on 2026-10-28" table
([record/secrets-audit-2026-10-27.md](../record/secrets-audit-2026-10-27.md))
maps each audit item to its commit and lists the ones still open.

The server keeps every secret its owner has in one table. Settings → Keys
shows the syncs' sign-ins and the named keys, Sources shows the MCP
connections, Drive → Passwords shows saved logins, and Settings → Billing
shows the key for the owner's own AI provider. A model never sees a value,
with the one exception under "Who can read what".

## The table

`credentials` has one row per secret, encrypted with the server's key, and
`kind` says what the row is for:

| `kind` | What it is | `key` | Read through |
|---|---|---|---|
| `source` | a sync's session or tokens | source id | `virtues_helpers::auth::vault`, by that source's skills |
| `box` | the server's own keys | name | `crate::secrets` (`Kind::Box`), core only |
| `env` | a named key a skill needs | variable name | `crate::secrets` (`Kind::Env`); skills that declare it; Settings → Keys with the owner proof |
| `login` | a saved password | site origin | `api/passwords.rs`; Drive → Passwords with the owner proof |
| `connection` | the sign-in for another service's MCP server | the connection's short name | `tools/connection.rs` |

- `box`, `env` and `connection` keys are unique within their kind. A site can
  have several `source` or `login` rows, one per account.
- A login's username is inside the ciphertext, so a database dump does not
  list which accounts the owner has. It does show each login's site and label.
- A revoked row keeps its id and its payload becomes a sealed `{}`.
- Three `source` keys are the server's own: the subscription key
  (`virtues_api`), the owner's AI provider key (`__byo_ai_key__`) and the
  ChatGPT plan sign-in (`__chatgpt_plan__`). Hand-kept lists hide them from
  the source list, setup status and the chat's context (`INTERNAL_SOURCE_IDS`
  in `api/credentials.rs`, `api/box_status.rs`, `api/circumstances.rs`).
  Making them `box` rows is in the audit's next tier.

Outside the table: `virtues.env` keeps `VIRTUES_ENCRYPTION_KEY` and
`DATABASE_URL`, since neither can live inside the table it unlocks.
`VIRTUES_API_KEY` and `AI_GATEWAY_API_KEY` are developer overrides and are
not owner secrets. Per-server secret files are listed in `box_files.rs`.

## One key

Decided 2026-10-25: simplicity comes before security for now. Every row is
encrypted with the one server key, so the server reads its own secrets at any
time with nobody present. The cost: a stolen server, or a copy of its disk,
gives up every secret on it, because the key is in `virtues.env` on the same
disk, and anything that runs with the owner's authority can read them. The
step up, if this changes, is a second key for `login` rows that the owner's
device keeps and the server has only in memory.

## Who can read what

- **Shipped code acts as the owner; other code runs in the sandbox**
  (`skill_runner/sandboxed.rs`): the server's data hidden, no network unless
  the owner allowed hosts, the restricted writer login for SQL, and only the
  keys it declares. A release build whose sandbox is missing refuses to run
  it.
- **A skill gets the values it declares, as environment variables.**
  `SKILL.md` lists `secrets: OPENAI_API_KEY` under `metadata`. An undeclared
  value is never passed, and a declared one that is missing fails the run
  with "Add OPENAI_API_KEY in Settings, under Keys." The server's key goes
  only to the shipped skills in `VAULT_KEY_SKILLS`
  (`skill_templates/skill.rs`), a list no folder can join. Any skill gets the
  keys it declares with no allow per skill: on 2026-10-28 the owner dropped
  decision 3, the per-skill allow decided the day before, along with every
  other per-skill permission
  ([archive/applet-shape.md](../archive/applet-shape.md)).
- **A model sees names, never values.** `sql_query` runs as
  `virtues_view_reader` and sandboxed skill SQL as `virtues_skill_writer`.
  Neither login has a privilege on `credentials`, `app_pair_token`,
  `app_publications` or `app_device`, and tests in `database/restricted.rs`
  pin that. On a server, model SQL refuses when its login does not connect;
  only dev and tests fall back to `SET LOCAL ROLE`. The Browser pane shows a
  filled password, one-time-code or card field as "(filled, value hidden)".
  Skill `schema_sql` is an open hole in this rule; see Open.
- **No chat turn gets a root shell or unrestricted SQL** (decided
  2026-12-02). The owner's shell on the server is the web terminal, which
  takes the owner proof. An older app that still asks for `sudo` gets ordinary chat.
- **Some actions need the app's own signature** (decided 2026-10-27, built in
  `0f5feff2b`). Revealing a password or a key, adding a device, changing who
  receives the assistant's requests, charging the card, the terminal and
  Start over each need a fresh owner proof: a one-time nonce
  the app signs with the device key. The header of `api/owner_proof.rs` is
  the list of routes. The server's own console socket is exempt, and an
  agent device is never accepted. Each reveal, enrollment and pair code
  writes an `app_auth_event` row. An app below command surface 15 tells the
  owner to update it and sends nothing.
- **The accepted gap.** Every other route stays open to any connection on a
  paired computer's `127.0.0.1:7117`. A web page in a browser there is
  excluded: the server refuses a write that arrives as the owner when its
  `Origin` is one the CORS layer would refuse (`refuse_cross_site_write` in
  `middleware/security.rs`, decided 2026-10-28).
- **`app_sudo_request` is empty and still exists.** Migration 0070 kept the
  table because the previous binary's sweeper fails without it after
  `virtues rollback`. A later migration drops it.

## Release order

The app updates before the server, so a server change normally only adds
what a released app can ignore, and a request field is only ever added. The
owner proof breaks that rule: a shell without `owner_proof_sign` (below
command surface 15) is refused its reveal, pair, AI key and terminal
requests by a server that carries `0f5feff2b`.

- That commit is on staging. Before a stable server release carries it,
  check that Mac, iOS and Windows shells at surface 15 or later are published
  on every channel owners use (`gh release list`).
- A current app against an older server works for reveals and pairing: that
  server issues no nonce and the app sends the request without a proof.
  Changing the AI key there fails with a message to update the server.
- `services/virtues-api` may deploy before or after any server release. A
  proxy build that answers 401 for `invalid_grant`, where the current one
  answers 502, lets a released server mark a working sign-in
  `reauth_required` when two refreshes race.
- The old named cookie fields leave the app only once every supported server
  release reads `jar`.

## Built

1. **One table** (`0062_one_secrets_table.sql`).
2. **Sessions with an expiry** (`credentials::jar`). A sign-in in the Mac
   pane hands over `jar`, every cookie with its flags. The server drops
   Cloudflare's cookies and sets `expires_at` from the login cookies, and
   attention warns three days before a session ends. Trap: `domain` arrives
   without a leading dot, so anything loading `jar` into a browser treats a
   `__Host-` cookie as host-only.
3. **One module for named secrets:** `crate::secrets`, for `box` and `env`
   rows.
4. **Declared keys.** A sandboxed run on Linux gets its values from a 0600
   `EnvironmentFile=` the unit cannot see, so they stay off sudo's command
   line and out of the journal.
5. **Keys in Settings** (`api/keys.rs`). `/api/keys` lists names only, and
   the chat's context gets a `keys` line with names only.
6. **Saved logins, server and page** (`api/passwords.rs`). The password and
   notes come only from `GET /api/passwords/:id/secret`. A login the key
   cannot open is listed as unreadable and can be removed.

## Slices left

6. **Saved logins in the Mac pane.** Not found in the code. After a sign-in
   in the pane, the app offers to save it. A saved login fills by row id: the
   server opens the row and hands the value to the Mac's browser host, which
   types it into the page and checks the frame's origin against the saved
   site. The value never appears in a tool result or a prompt, and the model
   still cannot type into password, one-time-code and card fields
   ([record/browser.md](../record/browser.md)).
7. **Importing logins.** Not found in the code. CSV exports from 1Password,
   Bitwarden, Chrome and iCloud Keychain become `login` rows. A row matches
   on site and username, so importing the same file again adds only what is
   new or changed.

## Open

- **Skill schema DDL runs as the server's role on the main pool,** including
  a `check_only` setup the model can call with no allow. The server refuses
  statements known to read another table, but any function a `CHECK` or
  `DEFAULT` calls still runs with that role's rights. The fix is one DDL
  login for all skill DDL that owns only the `skill_*` schemas, connects the
  way `database::restricted` does (never `SET ROLE`), with `EXECUTE` on
  functions there revoked from `PUBLIC`. A login per skill was dropped on
  2026-10-28.
- **Drive downloads with `?disposition=inline`** serve the stored type at
  the server's origin with no sandbox CSP (`server/api/drive.rs`). Move them
  onto `inline_type` and `STORED_FILE_CSP`, as message attachments did.
- **The Keychain move goes one way.** An older Mac build finds no seed in
  `box.json` and cannot connect until the owner pairs again.
- **The seed outside a keychain.** Windows and Linux keep the seed in
  `box.json`, so a program running as the same user can read it and sign the
  owner proof (dated TODO in `apps/web/plugins/reach/src/store.rs`).
- **A swapped lake makes the hand-back miss.** Restore hands the lake and
  skill folders back with `chown -R` by path. If code running as the service
  user moves the filled folder aside first, the server cannot write its lake
  until `sudo virtues migrate`. Nothing of root's is exposed.
- **The start-time key check only reports** (`secrets::check_key_at_start`).
  Nothing stops the server sealing new rows under the wrong key.
- **`make dev` serves Vite on every interface** (`vite dev --host`), so a
  client on the developer's network that opens port 5173 is the owner of the
  dev server.
- Confirm on a live server that `virtues` is not a superuser, that the reader
  and writer logins connect, and that neither has a grant on `credentials`.
- Whether a password manager fills inside the Mac app's WebKit view, which
  decides how much slice 6 matters.
- Whether a login should also store a TOTP secret, which makes the server a
  second factor as well as the first. Passkey export was not checked.
