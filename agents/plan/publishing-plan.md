# Publishing: shared pages served by the box

> **STATUS 2026-10-06: wave 1 core sharing built; the loader is live at `s.virtues.ch`.**
> A page is served **by the box**. A visitor's browser reaches it as an iroh
> endpoint (iroh compiled to WebAssembly) through the relay we already run,
> encrypted end to end. Not built: handles, a link password, paged print, the
> GitHub and S3 destinations, and waves 2 to 4.

## Goal

Anyone, including people who do not run a website, can make a page in virtues
(a trip for two, an invitation, a plan) and send a link that opens on any
phone. Every design has to pass this test:

> A person with a virtues box and nothing else (no GitHub, no domain, no idea
> what a token is) gets a working link in one sheet, and no company stores or
> can read what they shared.

Every "bring your own" option fails the first half. Every hosted option,
including an encrypted one, fails the second.

## Rules

> **virtues's servers may name a box, carry its traffic, and connect visitors
> to it. They never store or read the content.**

> **If virtues.com shut down tomorrow, would the box still store everything
> and still work for its owner?**

Yes: links stop resolving and nothing is lost. Synology and Plex links also
die while the server is off, and their users accept it.

## What is built (wave 1)

| Piece | What it does | Where |
|---|---|---|
| Publications | A page, a chat or a skill's site frozen into a bundle with a token, an expiry (30 days by default), an open count and a revoke | `app_publications` (0043, 0044, 0047), `api/publications.rs` |
| The freezers | A page goes out with refs as names, Drive images inlined and outside images left out. A chat goes out as its visible words only: no tool calls, results, reasoning, sources or attachments | `api/publish_page.rs`, `api/publish_chat.rs` |
| The door | A separate process and its own iroh endpoint with its own key, accepting any EndpointId on `virtues/publish/1`. It reads the bundle directory and holds no database credentials and no box identity | `crates/virtues-door`, supervised by `virtues-core/src/door.rs` |
| Live pages | A page that reads data shares as a snapshot (rows baked in) or live: the page sends approved query keys through the loader and the door to the core, which runs only those, read only | `crates/virtues-door/src/core.rs` |
| The loader | One static page for every link: iroh as WebAssembly plus a renderer that shows the page in a sandboxed frame, with a timeout and an offline message | `apps/loader`, served at `https://s.virtues.ch/` |
| The Share sheet | The page as it will appear, what leaves, the expiry, Create link, update under the same link, and revoke. Only the person can publish; the model cannot | `components/skills/ShareSheet.svelte` |
| Shared links | Settings lists every link with a way to turn it off | `SharedLinksView.svelte` |

The door's key is stored sealed as a box secret, and each page's bytes are in
`app_publications.page`, so the core rebuilds the bundle directory before
starting the door and a restored box serves its links again. The door starts
with the first link and stops after the last revoke.

The old page share is removed. Its table, `app_page_shares`, still waits for a
migration to drop it. The chat tool `publish_to_github` was removed on
2026-10-10.

**Wire protocol** on `virtues/publish/1`: one bi-stream per request, a JSON
request line (`page`, `query`), a one-line JSON status header, then the body.

**The door's limit.** A complete compromise of the door yields what the owner
already chose to publish, and it cannot speak as the box because it never had
the box's key. Reject any design that needs the door to reach more.

**"What leaves" is the most important screen.** It has to name every image,
every subject a link dereferences and every query with its rows, and flag
anything private-looking (a phone, an address, a confirmation code). A page
that mentions `[@Nick]` must not quietly carry Nick's number.

## Measured (2026-10-05 and 10-06, a spare box behind office NAT)

- First paint in about 0.6 s through the relay, on laptop Chromium and in iOS
  Safari in the Simulator. A 1 MB page moved at about 7.5 Mbit/s.
- The loader is 0.95 MB gzipped before `wasm-opt`.
- **A stopped box makes `connect` hang.** The relay does not report an absent
  peer, so the loader has its own timeout.
- Probes from inside the sandboxed door were denied the box's env file, the
  Postgres socket directory and the core's port on loopback. The bundle
  directory was readable and read only.
- The whole loop ran on a real box: a live link started the door, its approved
  query returned fresh rows, the open was counted, and revoking deleted the
  bundle and stopped the door.

## Decided

2026-10-05 unless dated otherwise.

- **The loader lives on `virtues.ch`**, the relay's domain, so shared pages
  never load on the domain that has account and billing sessions.
- **Two link forms, both valid permanently.**
  - `s.virtues.ch/#<door-key>.<token>`, about 81 characters. virtues stores
    nothing. The core builds this form today (`api::publications::link_for`).
  - `virtues.ch/<handle>#<token>`, about 35 characters. atlas maps the handle
    to the door key and nothing else. That is naming, which the rules allow,
    and it costs the trust anyone places in DNS: virtues could point a handle
    at an impostor door. Not built.
  - The part after `#` never leaves the browser. A short id that maps to the
    token itself is refused, because virtues would then store the secret.
- **One door key per box.** Anyone with two of a box's links can tell they
  came from the same box. The Share sheet was to say so; that line was not
  found in the code.
- **The door key is the box's link identity.** Losing it ends every link, so
  it goes into backups and restores. "New door key" is an explicit "end all my
  links" action; the button is not built.
- **Preview cards: decided against for now (2026-10-06).** An unfurler never
  sees the `#`, so a per-link card would put an identifier in the visible
  path and `s.virtues.ch` would learn which link is opened. Every link shows
  the same generic card.
- **Publishing is part of the subscription**, as Nabu Casa's remote access is.
  The DIY path (own relay, own domain) arrives with wave 3.
- **Abuse policy is deferred.** Before any public launch: a stated policy
  (virtues routes traffic and does not read it; on a valid report it stops
  routing a door key) and terms to match.

## Not built

### Wave 2: simple collaboration

Writes the page declares at publish time (a checklist tick, an RSVP, a vote, a
comment), approved on the Share sheet like queries in reverse, through a
separate **edit link**. Writes are size-capped and land in that publication's
own table, **marked as guest input**: the box's AI reads guest rows as data,
never as instructions, because a stranger's text reaching the agent is a
prompt-injection path. No guest writes until that marking exists. Open
viewers get updates pushed.

### Wave 3: reach and speed

- **Own domain** (see Funnel below).
- **Direct connections.** A browser endpoint is relay-only today because a
  browser cannot send UDP. iroh's custom transports (WebRTC, or WebTransport
  with certificate hashes) would let most visits hole-punch to the box. The
  external crates were experimental in August 2026. The link, the box and the
  door do not change.

### Wave 4: full co-editing and box-to-box sync

Two people editing one document live, and two boxes keeping a shared project
in sync (`iroh-docs`, or the page editor's CRDT). The sheet must state one
privacy fact: data synced to another box cannot be pulled back by revoking.

### Other pieces

- **Handles** (above), which need atlas. **A link password.**
- **Download HTML**, **S3-compatible storage**, and **GitHub** through a
  virtues GitHub App connected by device flow and scoped to chosen repos, with
  no secret on the box. These live under "Publish to…", a destination
  connector kind.
- **Paged print** (`@page`, break control) on the freezer. PDF is the
  browser's print dialog, never a headless browser on the box.
- **Box-to-box viewing:** another owner's app dials the door over native iroh.
- **Per-box caps at the relay and a one-tap pause on the box**, for floods on
  a home uplink.
- **"Ask about this page"**, answering only from what was shared, after wave
  2. A guest talking to the owner's assistant is not planned.

## Funnel: a public site on your own domain (later)

For pages that want link previews, search indexing and no JavaScript: an SNI
router beside iroh-relay forwards TLS for a hostname over the publish ALPN,
and the box holds the certificate (the key never leaves the box, and the owner
adds one DNS record). Own domain first, since then the owner runs the DNS and
virtues cannot mint a certificate for the name.

A shared virtues domain would need what the archived relay design learned
([networking-relay-tee.md](../archive/networking-relay-tee.md),
[relay-control-plane.md](../archive/relay-control-plane.md)):

- **The CA rate limit is a launch gate.** Let's Encrypt caps new certificates
  per registered domain per week, and every box's name shares that bucket.
  Apply for an override early and plan a second CA.
- **The Public Suffix List**, and one hostname per box with pages at paths.
- **Whoever runs DNS can mint a certificate for a box's name.** Make it
  detectable: CAA records bound to our ACME account (RFC 8657), plus
  Certificate Transparency monitoring wired as a real alert.
- **The privacy hardening was never built.** Describe the relay only as
  "forwards bytes it cannot decrypt, and sees which box and when."

## What accepting strangers costs

Before the door, nothing reached the box's HTTP code until iroh had checked
the peer's key. Now anyone can send bytes to the door.

| Exposure | Answer |
|---|---|
| Discovery | no hostname per box, nothing in CT logs; unguessable tokens; one uniform "not found" |
| A bug in the public code path | a separate sandboxed door with no database credentials |
| Floods | per-box caps and a pause (not built) |
| Phishing that damages the loader's domain | content in a sandboxed frame under a bar that says where it came from (it does not name the box yet); refuse a revoked EndpointId at the loader; stop routing on abuse |
| Relay metadata (which box, when) | stated plainly; a direct transport removes the relay from most visits |
| Visitor IPs reaching the owner's box | not passed through by default; say so either way |
| Legal notices | go to virtues as the router; the response is to stop routing that door key, without reading the content |

## Rejected

- **virtues hosts the content,** in plaintext or as encrypted blobs with the
  key in the URL fragment. Either way the content lives on our servers and the
  box is not the server.
- **A terminating tunnel** (Cloudflare Tunnel, ngrok). The vendor can read the
  traffic.
- **Tor only.** It does not open on any phone.
- **Our own WebRTC stack on the box.** A second networking system for one
  feature.
- **Funnel as the default.** Per-box certificates, a CA rate limit, names in
  CT logs and virtues able to mint a certificate, all to buy link previews.
- **Port forwarding as the path.** It exposes the home IP and needs router
  skills.
- **A pasted GitHub token, or the owner's ambient `gh` login.** Nobody makes a
  fine-grained token, and the ambient login covers every repo.

## Open questions

- **Relay load.** Until a direct transport lands, every visit's bytes cross
  the relay.
- **Link previews.** Is a generic card acceptable, or does the Share sheet
  offer an owner-written preview (a title, one image) that the loader domain
  serves, which means virtues stores that much?
- **Handles.** Chosen by the owner or assigned; how they are claimed, changed
  and released, and what an old handle does after a change.

## Still to verify

- A page opens on a real phone over cellular, and the relay host's logs show
  EndpointIds and byte counts and nothing else.
- With the box unplugged the link shows the offline page within seconds.
- A test shows the door serves nothing outside the requested publication for
  path traversal, oversized headers and other publications' tokens.
- A frozen bundle renders the same on screen, in the print dialog, and as a
  downloaded file opened with the network off.

## When to delete this plan

Delete it when a person with only a box can make a page, share a link, update
it and revoke it. Replace it with a manual page on sharing and a record of
three decisions: a published page has the same constraints as a skill's site;
virtues may name a box, relay its traffic and connect visitors to it, but
never stores or reads the content; and the box is the server, with virtues
relaying traffic only until a direct connection exists.
