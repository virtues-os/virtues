# Sign-ins: keeping a site session alive

**Status:** Proposed 2026-11-19. The owner's decisions are under "Already
decided", three from 2026-10 and three from 2026-12-08. Three parts of slice 1
are built; none has run against a live site. Slices 2 to 4 are not built.

Some syncs have no API to use, so they act as the owner's browser: the owner
signs in once in the Mac app, the app hands the session's cookies to the
server, and the sync uses them. This plan covers keeping that session fresh,
saying clearly when it ends, and signing in again with little work.

## What exists today

- **One sync replays a session:** Instagram (`skills/sources.toml`, the
  `login` entry). Grok was removed on 2026-11-20, and X now signs in through
  the OAuth proxy.
- **claude.ai and ChatGPT answer only a real browser.** A visible Chrome on a
  server, signed in by the owner, read both, with memory peaking at 1.5 GB
  ([record/ai-chat-sync-spike-2026-10-23.md](../record/ai-chat-sync-spike-2026-10-23.md)).
  No sync is built on this.
- **The hand-over happens once, at connect time.** The Mac app's Browser pane
  keeps a cookie store (`site_jar` in `apps/web/src-tauri/src/browser.rs`).
  The server records when the login cookies expire (`credentials::jar`) and
  warns three days before. Cookies a site reissues during a sync are dropped,
  and nothing renews a session.
- **Saved passwords** ([secrets-plan.md](secrets-plan.md)) cannot be read by
  any sync, tool or model.

## Slices

1. **Keep the cookies a site reissues.** Built: a session sync that meets a
   login redirect marks its sign-in for reconnect
   (`virtues_skills::http_client_no_redirects`); a sync whose sign-in needs
   the owner is left out of the failed-skill items, so the sign-in's own item
   is the only one; and the sync replays the session with the user agent of
   the browser that made it (`browser_login_user_agent`,
   `virtues_skills::session_user_agent`). Left: a sync skill is not given the
   server's encryption key, so it would return the reissued cookies in its
   output and the runner would merge them, guarding against the owner signing
   in again during the run. Measure which cookies the site reissues on a live
   session before building this.
2. **The Mac app re-sends cookies** at launch, once a day, and when the
   server marks a sign-in for reconnect. If the Mac's copy is still signed
   in, the sync recovers and the owner sees nothing. A sign-in with no expiry
   recorded gets one then.
3. **Signing in again from the notification.** The attention item opens the
   site's login page in the Browser pane. For a site the owner has allowed,
   the shell fills the saved password and the authenticator code itself, a
   model never sees the values, and the owner gets the page for anything
   else. This depends on slice 6 of [secrets-plan.md](secrets-plan.md), which
   is not built.
4. **A browser on the server.** A visible Chrome, started when a sync needs
   it and stopped after, with a memory cap. It serves the sites that cannot
   be replayed, and it signs in again while the Mac is asleep. If the server
   runs on the owner's Mac, slices 2 and 3 cover most of this.
   - It answers the same `browser_*` requests as the Mac pane
     (`virtues-core/src/browser.rs`), so `browse` and every skill work with
     whichever host is present: the Mac when it is connected, the server's
     own browser when it is not.
   - It keeps a profile on the server, so a sign-in lasts across runs, and it
     takes cookies the Mac pane sends (slice 2) into that profile.
   - It signs in with a saved login: the shell types the password and the
     authenticator code into the page, and no model sees either value.
   - The 2026-10-07 spike hung a box when Chrome ran with no memory cap, and
     X's Cloudflare refused the `HeadlessChrome` user agent. Both are things
     to set up, not reasons against the slice.
   - For an SMS or email code, the server first looks in the owner's mail and
     messages with an immediate fetch, because scheduled syncs deliver them
     minutes late. If it cannot find the code, the app asks the owner.
   - For a tap on the owner's phone, or a passkey, the app says so and waits.
   - A failed sign-in is never retried on a schedule. Repeated automated
     failures can lock an account.

Tests to run before slice 4, untested in the 2026-10-23 record:

- Whether a session moved from the Mac to a server Chrome survives.
- Whether a site extends a session when it is used. claude.ai's login cookie
  was issued for 28 days and ChatGPT's for 90.
- A real sign-in on the server through a challenge and a second factor, on an
  account the owner agrees to use.

## Already decided

- No TLS impersonation, stealth patches, hidden automation, challenge solving
  or moving a Cloudflare clearance cookie between browsers (2026-10-23).
- No browser extension for collecting sessions (2026-10-23).
- The server's browser is never streamed to the owner as their own browser
  (2026-10-07, [record/browser-spike.md](../record/browser-spike.md)). It
  can still run unattended for syncs and skills.
- A browser on the server is fine and is likely how unattended sign-ins have
  to work. The owner, 2026-12-08: "this is okay! this was due to other
  errors ... Likely this is what we'll have to do."
- The server signs in with a saved username and password itself, as well as
  using cookies from the Mac. The owner, 2026-12-08, on whether the server
  should take them: "ABSOLUTELY HANDLE THIS". This answers what was open
  decision 1 for the server browser.
- A server at home on the owner's network shares the Mac's address, and the
  owner reports that moving a session between them works (2026-12-08).
- A skill may browse. The owner, 2026-12-08: "A skill should be able to
  browse." Today `browse` and the `browser_*` tools are taken out of every
  skill run (`tools/mod.rs`, test
  `an_skills_allowed_tools_narrow_what_its_run_is_offered`). A skill that
  names `browse` in `allowed-tools` gets it whenever a browser is present:
  the Mac's, or the server's once slice 4 exists.
- A sign-in that needs the owner becomes one Inbox item per site, and the
  owner signs in live for the assistant (owner, 2026-12-08, answering yes to
  this shape):
  - The server first signs in by itself with the saved login. It raises the
    item only for what needs a person: an SMS or email code, a "was this
    you?" check, a captcha, or a rejected password.
  - One item per site, under the Virtues pill, however many skills need the
    site. It is never repeated, and a failed sign-in is never retried on a
    schedule.
  - The item's "Sign in here" opens the live view of the server's browser
    at that site's login page. The item leaves by itself once the site
    reads as signed in.
  - A chat waits for the owner through `browser_handoff`, as it does today.
    A scheduled skill run does not wait: it finishes the rest, reports the
    site as not checked, and the server reruns the skill's skipped part once
    the owner has signed in.
  - The live view and "Sign in here" are planned in `box-browser-plan.md`,
    which should carry these two decisions when it is committed.

## Open decisions

1. Whether the server browser may use any saved login, or only sites the
   owner marks for it.
2. Whether the server may store an authenticator secret beside the password.
   A server with both has every factor for that account.
3. Whether slice 4 is built before the server runs on Windows.
4. Which sites get a server browser sync first.

## Choosing how a new source syncs

In order of preference: an official API, an export file for the first load,
sharing into Virtues from the phone ([bookmarks-plan.md](bookmarks-plan.md)),
session replay, the server browser. The last two break when the site changes
and put an account at some risk, so a source uses them only when the first
three do not exist. Check a provider's terms for AI use before adding a
source.

## What each persona gets

The primaries keep getting their saves and chats, with at most one clear
request when a site needs them. The tech prosumer gets a server that signs
itself back in. Someone in recovery sees one notice for a dead sign-in, with
no repeats and no counts. For the data sovereign, passwords and codes stay on
their server, and the manual says what the server sends to each site.
