# Onboarding and setup

> **Order of authority:**
>
> 1. [onboarding-diy-plan.md](../plan/onboarding-diy-plan.md): the current
>    design, for a person who installs the server on their own always-on
>    machine and then connects the app to it. That is the intent.
> 2. The code: `virtues-core/src/main.rs` (`print_link_output`),
>    `virtues-core/src/cli/link.rs`, `virtues-core/src/api/pair.rs`,
>    `virtues-core/src/maintenance/pair_rotator.rs`,
>    `virtues-core/src/api/box_status.rs`,
>    `virtues-core/src/api/getting_started.rs`,
>    `virtues-core/src/api/identity.rs`,
>    `virtues-core/src/api/setup_pass.rs`,
>    `virtues-core/src/api/thread_suggestions.rs`,
>    `virtues-core/src/api/findings.rs`,
>    `apps/web/src/routes/(onboarding)/onboarding/`,
>    `apps/web/src/lib/components/setup/`,
>    `apps/web/src/lib/components/recovery/reconnect.svelte.ts`,
>    `apps/web/src-tauri/ui/connect.html`.
> 3. This file: what is built.

Virtues sells no hardware. Setup has one path: install the server from a
terminal, then pair the app with the code the install prints.

---

## Four rules the design follows

1. **The server's half of setup happens in a shell.** A user who ran
   `curl virtues.com/sh` is already in one, so the install ends there with a
   code to type into the app. Someone who opens the app first meets Setup's
   "Where Virtues runs" page, which shows that same command and never
   installs anything itself. There is no separate dev domain.

2. **The app handles onboarding and the CLI handles infrastructure.** One
   setup state lives on the server (`/api/setup/state`) and both the app and
   `virtues status` read it. The CLI never runs an account, billing or OAuth
   flow, because a terminal is a poor interface for those.

3. **The transport used for setup is separate from long-term reachability.**
   Pairing needs the device and the server to reach each other once, on the
   local network or through an SSH forward. Remote reachability (iroh over the
   Virtues relay) is reported after setup, on the network where the server
   lives. Overlays and VPNs are never mentioned during setup.

4. **Auto-enable nothing, auto-notice everything.** Virtues never installs,
   configures or recommends a transport, but it detects the ones that exist.
   The SSH session the install ran in becomes the `ssh -L` hint in the
   handoff; a user-run overlay (Tailscale, WireGuard) becomes "Available via
   your own network" in the network summary (`net_check.rs`, `detect_byo`).
   Network detail is shown in steps, never all at once: nothing during the
   installer's preflight, the SSH hint in the handoff, a hint after 90 seconds
   in which nobody paired, and full detail in `virtues doctor`. The
   **headline is a weather report**: it states a fact about the network and
   never instructs, blames or says "wait". Instructions live in the guidance,
   which only `virtues doctor` prints. Network state never blocks the user
   from moving forward.

---

## Installing the server

```
curl -sSL https://virtues.com/sh | sudo sh
  installer (tools/virtues-installer/src/flow.rs): preflight → inference mode
    → packages, security updates (--appliance), hostname → user and database → release
    → install manifest and env file → bring-up → systemd unit → restart
  → runs `virtues pair --no-wait` as the service user, with the env file
      loaded and VIRTUES_NO_BANNER=1 (`print_pairing` in platform/mod.rs),
      then one line: open the Virtues app and enter the code or scan the QR
  → handoff (print_link_output in virtues-core/src/main.rs):
      "Your server is ready", "Get the app" with https://virtues.com/downloads,
        and the 6-digit code with how many minutes it lasts
      a terminal QR code of the line "http://<LAN IP>:8000   123 456"
      [over SSH] the `ssh -L` forward recipe (cli/link.rs, ssh_handoff_block)
      "Don't have the app yet?" with the downloads link, and the plain
        statement that a browser cannot pair
      "If the app can't find this server, paste one of these lines into it:"
        each address the server answers on, each followed by the code, plus
        the global IPv6 origin when there is one
```

Linux is the only server platform today. A server on a Mac is planned in
[macos-server-plan.md](../plan/macos-server-plan.md); Setup's "This Mac, for
now" choice waits on its slice 6.

**The handoff never prints a pairing URL.** A browser cannot pair: the
credential is an allowlisted iroh key and a browser tab has none.
`POST /api/pair/consume` accepts only the app, sensor, CLI and agent kinds,
and the `/pair` page (`apps/web/src/routes/(auth)/pair/+page.svelte`) only
explains this. A pairing link would send a user without the app to a dead end.
The test `handoff_block_offers_no_browser_pair_link` in `cli/link.rs` enforces
it.

**LAN IP, not mDNS, inside the QR.** Phone cameras and Android in particular
resolve `.local` names unreliably, so the QR line uses the raw LAN address
(`cli/link.rs`, `forward_host`). The QR holds the same short-lived code as the
printed line and never a key.

---

## The pair code

`api/pair.rs` and `maintenance/pair_rotator.rs`. Six digits, shown `123 456`.
Digits because the main use is a person typing what they read.

- **While the server is unclaimed** there is one standing code. It pairs
  one device and is then used up, and the rotator mints a new one every 15 minutes
  (`STANDING_ROTATE_INTERVAL_MIN`); the old one stays valid for 5 more
  (`STANDING_GRACE_MIN`), so a code read just before a rotation does not
  expire while the user types it.
- **At the first pairing** every standing code is expired
  (`expire_standing_codes`). A code that stays live on a claimed
  server is a permanent password anyone on the network can guess at. The
  rotator keeps running, so a server reset back to unclaimed gets a code
  again.
- **After that**, `virtues pair` and `virtues device add` mint a one-time
  code that lasts 30 minutes (`CLI_REDEEM_TTL_MIN`). `cli_pair_code` picks
  between the two. Codes minted from inside the app (Devices, "Add a
  device", and Setup's device steps) last 5 minutes
  (`AUTHORIZED_REDEEM_TTL_MIN`).
- **Stored hashed.** Only `SHA-256(code)` is matched. The standing code's raw
  value is also stored encrypted so that `virtues pair` on the server can
  print it. It is never served over the network.
- **Guessing is limited per source IP**: 10 consume attempts per 30 minutes
  (`middleware/rate_limit.rs`). There is no server-wide lockout, because that
  would let anyone on the network lock the owner out.

Claimed means "a human brought a device": `pair::paired_device_count` and
`pair::is_unclaimed` exclude the loopback console row and agent devices.
`is_unclaimed` returns false on a database error, because a claimed server
wrongly treated as unclaimed would hand out a standing code.

Before an owner exists the server calls itself "Virtues 4812", a number from
its machine-id (`codename::box_number`), in the app's server list and in
`/api/identity`. After pairing it goes by the owner's name ("Nick's server",
`identity::box_label`). There is no box-naming step.

---

## The connect page

`apps/web/src-tauri/ui/connect.html` is compiled into the app binary and
served from it (`src-tauri/src/lib.rs`), ahead of any OTA overlay or baked web
assets, so a stale web bundle can never replace it. It is vanilla HTML with no
build step, because it draws before the SPA exists.

Who opens it:

| Device | Unpaired | Paired |
|---|---|---|
| Mac | `/onboarding` from its own baked copy (`src-tauri/src/main.rs`) | its own copy; `/reconnect` when the server refuses or does not answer |
| iPhone | `/onboarding` from its own baked copy; `connect.html#existing` only for the QR scanner | `connect.html`, which sends it on to its server |
| Windows, Linux | `connect.html`: network search, address and code, pairing | the server's copy of the app through the loopback, or `connect.html#reset` / `#unreachable` |
| Android | `connect.html` | `connect.html` |

The scanner (`#existing`, `acceptScanned`) accepts two things: the server's
QR line, which it splits with `Router.splitPasted` and pairs by address, and
a paired computer's handoff QR (`plugin:reach|pair_handoff_accept`). After a
phone pairs it opens `/onboarding?paired`, which Setup turns into this
device's own step (see "A device that has just paired" below).

`connect.html` keeps its own copy of the pasted-line split and the error
wording in `setup/pairing.ts`, because it loads nothing. Both go when Windows
and Linux carry their own copy of the app (dated TODO in `pairing.ts`).

Its look is copied by hand from `themes.css` `:root` for the same reason.
Every user-facing string says "server"; code identifiers and comments still
say box.

The reconnect screen (`apps/web/src/lib/components/recovery/reconnect.svelte.ts`,
route `/reconnect`) runs from the device's own copy and tells apart four cases:
the server is back, the server refuses this device (pair again), this device
is offline, and no answer. It checks the device's own pairing first, since a
missing or unreadable key is fixed only on the device.

---

## Setup

**Setup is one linear flow** at `/onboarding/[[step]]`, and it is the only
place any of its steps runs. The app has no Setup tab, rail tile or drawer
row. The order is `orderFor` in
`apps/web/src/lib/components/setup/setup.svelte.ts`, exported as `ORDER`:

```
Welcome → Server → You → Your AI → this device → the other device
        → Chats → Connections → Meet yourself → app
```

On a phone (the iPhone app, or a phone's browser) the phone step comes before
the Mac, because it is the device in hand; everywhere else the Mac comes
first. Server, You and Your AI are required (`REQUIRED`). Meet yourself is the
close and cannot be set aside. The two device steps, Chats and Connections
offer Skip for now.

| Step id | Progress label | Component | Done when |
|---|---|---|---|
| `welcome` | Welcome | `steps/StepWelcome.svelte` | this device moved past it, or the server is no longer fresh |
| `server` | Server | `steps/StepServer.svelte` | this device has a server (`prePair.active` is false) |
| `names` | You | `steps/StepNames.svelte` | the server's `introductions` step is done |
| `ai` | Your AI | `steps/StepAi.svelte` | the server's `connect_ai` step is done |
| `mac` | This Mac, or Your Mac | `steps/StepMac.svelte` | messages, browsing or app sessions are arriving, or this device left it by Continue for this pairing |
| `phone` | This iPhone, This iPad, or Your phone | `steps/StepPhone.svelte` | locations, Health, recordings or photos are arriving, or this device left it by Continue |
| `chats` | Chats | `steps/StepChats.svelte`, `LocalAgentImport.svelte` | chat history from any site has arrived, or this device left it by Continue |
| `more` | Connections | `steps/StepMore.svelte` | the server's `connect_world` step is acknowledged |
| `meet` | Meet yourself | `steps/StepMeet.svelte` | this device went on from it into the app |

Your AI comes before the devices because the Mac, the phone, the chats and
the connections all send data that the server's AI reads as it arrives, and
the setup pass that fills Meet yourself needs AI. The names come straight
after the server, so the assistant has a name before any step uses it. The
devices come before the accounts because Messages and Safari history take
longest to arrive. Chats follow the devices because exports arrive by email,
sometimes days later.

The step id `subscription` was renamed `ai`. The route's
`[[step]]/+page.ts` redirects `/onboarding/subscription` to
`/onboarding/ai` (308, keeping the query) with `renamedStep()`, so a bookmark
or an older shell still opens the step.

The founder's letter is not a step: a standing pair code lasts 20 minutes at
most (`STANDING_TTL_MIN`), so nothing stands between opening the app and
pairing. The letter is a default page every server makes once
(`api/default_pages.rs`, with About Virtues and How to use Virtues), and it
waits in Pages. Setup doesn't link it.

### How the pages look

Every step but Welcome is a sheet of paper (the theme's surface) on the desk, set 40px in from every
edge of the window, with a watercolor (`static/onboarding/ridgelines.webp`)
standing along the bottom of the window and showing in that frame.
`lib/components/setup/setup.css` draws it on the app's theme tokens. On a
phone, or any window under 720px, the sheet fills the window and the
watercolor goes. From You on, once a background is picked, the window shows
it in the watercolor's place, drawn by the app's `Background.svelte`
(`.setup-window-scene`); on a phone it isn't loaded at all.

Along the top of the sheet is the page bar (`SetupBar.svelte`), drawn like
the app's own page bar: back and forward between steps, then the path
"Setup / <step>". "Setup" opens a popover (`lib/floating`) listing every
step, Welcome first. A step behind the current one shows what was chosen
there (Welcome's answer, the name and home city, "Paired", "Imported",
"Export requested", "Connected", or "Not now" for a skipped step) and is a
button back; a later
step that can already be entered is a button; the current one is marked
(`aria-current="step"`); the rest are quiet text. Connections says
"Connected" only when this device left it by Continue, since Skip and
Continue settle it the same way on the server. Chats says "Export
requested" when this device left it by Continue and no chats are on the
server yet: Continue shows there only once chats are in or an export was
asked for. The list is plain buttons,
with no menu roles. Arriving on a step, by the bar or any other way, moves
focus to its heading. While Setup closes, the bar is inert like the step. On the Mac a drag region runs along the top of the
window.

`StepFrame.svelte` lays out each page: the title in the serif at Welcome's
size (48px, 36px on a phone), one sentence under it, the step itself, then
the ways on. Inside the sheet the ways on stand at its bottom right, in
reading order with the main one last, and stay in view while the step
scrolls, so Continue is in one place on every step and Tab reaches it last.
The main way is the app's `Button`, at 200 × 44 there; the other ways are
`TextAction quiet`. A submit button in the ways names its form (`Button
form`). Framed lists are the app's `<Card list>`, and a native radio group
is one framed list of rows. `.setup-quiet` is secondary text. Under a
coarse pointer every control in the frame reaches 44px, and field text is
16px, so iOS does not zoom into a field. `Segmented` gets there with 40px
buttons inside its 2px padding. The one exception is a `TextAction inline`
inside a sentence, which keeps the line's height, because a 44px box around
a word would take taps meant for the lines above and below it. A step that leaves by Continue
records it (`setup.pass(id, 'continued')`), so a device set up here counts
as done before its first rows arrive; Skip records a plain pass. The
recovery screens use `StepFrame.svelte` and `setup.css` too, without the
sheet.

### The steps

- **Welcome** (`StepWelcome.svelte`) is the one designed page in Setup. It
  fills the window, light only, with no page bar. It asks "What brings
  you here?" with the note "You get all of Virtues either way. This sets what
  you see first." Under that are two columns of one height. On the left are
  the five answers as one list of radios between hairlines, with **Begin
  Setup** under them. Their copy is in `$lib/settings/startWith`: Insights
  about my life, A journal that writes itself, A second brain that fills
  itself, Knowing my normal, and Owning my data outright. On the right, under
  the line "An example week. Pick an answer to see what Virtues makes of
  it.", ten pieces from an invented week lie on the desk with no box around
  them (`welcome/life.ts`, `WelcomeSheet.svelte`). The sheet is scaled to the
  left column's height. Picking an answer turns the pieces into a picture
  of it: a sleep insight, a day page beside its timeline, threads by week
  with what the server caught, a resting heart rate chart with six
  measures, or the ∴ on a dark panel. The
  first visit on a device opens with "Welcome to Virtues" in the middle of
  the window; a later visit, or reduced motion, skips it. The answer is
  optional. It is the profile's `start_with`, kept out of the assistant's
  prompt. A pick waits on this device (`virtues-setup-start-with`) until a
  server takes it: 600 ms after the last change, so arrow keys moving
  through the answers save only the one they stop on, or, before pairing,
  at the first `refresh` once this device has a server. Saves run one at a
  time. The waiting copy is removed once saved, so from then on the server's
  copy, which Settings changes, is the answer. A failed save waits for the
  next `refresh`; a server that refuses the answer (one older than this
  question) is not asked again until it changes. Meet yourself puts the part
  the answer names first.
  `/onboarding` opens on Welcome only while the server is fresh: You and
  Connections both still open (`fresh`). A setup further along resumes at its
  step, and Welcome stays first in the list, always reachable, so it can be
  opened again. **Begin Setup** goes on to the next step still to do.
- **Server** runs only on a device that has no server yet and carries the app
  itself: the iPhone and the Mac (`prepair.svelte.ts`). Anywhere else it is
  done, because nothing reaches Setup there without a paired device. Opened
  on a paired device (from the list, or by its address), it shows the same
  where page (`paired`), with one line, "This Mac is paired with your
  server", plus "at {address}" when the page knows it (the address paired
  with in this launch, `prePair.pairedAt`, or the page's own host where the
  server serves it, `servedFrom`), and **Continue** in place of **Find my
  server**. Continue stays whichever card is picked, and goes on to the next
  step still to do. The route has no
  separate paired page. Its phases are listed in the `StepServer.svelte`
  header:
  - **where** opens first, before any network search, as "Where Virtues
    runs", with the sentence "Virtues runs on a computer you own, called
    your server." Its answers are two compact cards side by side, one radio
    group (the arrows move the pick), each with a line drawing on the left
    (`ServerPicture.svelte`), a serif title and one line beside it. Hover
    darkens a card's edge; the picked card's edge turns to ink:
    - **A separate server**, marked Recommended and picked to start: a mini
      computer at home that stays on. Under the cards it shows **Choose a
      mini computer** (`SERVER_GUIDE_URL`, virtues.com/server, which is
      being rewritten as the hardware guide; dated TODO in the component)
      and the install command. Once that server is installed, the way on
      is the band's **Find my server**.
    - **This Mac, for now** (or "This computer"): start here and move to a
      mini computer later, with "Not recommended for lasting use" under its
      line in the error color. Under the cards it says what installing will do:
      Virtues downloads its server here and installs it, macOS asks for the
      password once, this app pairs with it, and while the computer sleeps
      the phone keeps what it collects and sends it later; a move to a mini
      computer comes later from Settings › Server › Move your server.
      The way on is **Install on this Mac**. In the Mac app from command
      surface 23, two radios above it choose the build: **Released** (the
      default) or **Early**, in the words Settings › Updates uses. The app
      sends `stable` or `prerelease` and runs `virtues.com/sh` or
      `virtues.com/sh-pre`. Until a stable release carries the server for
      macOS, Released ends with a sentence that says to choose Early.

    Under the cards and what they say, a band in the accent color:
    **Already have a server?**, "Find it on this network, or type its
    address and code." (on an iPhone that can scan, "Scan its code, …"
    first), and **Find my server**. On a device that is already paired, a
    line saying so takes the band's place, and the way on is **Continue**.

    While an install on this Mac runs, the page lists every section of it
    from the start (`INSTALL_STEPS`, worded as `server_install.rs` words
    them, then "Pairing this Mac with it"): done ones checked, the one under
    way with a spinner, the rest in the subtle color, under a bar in as many
    parts. Beside them, "While you wait": a mini computer keeps Virtues
    running while this Mac sleeps, with **See mini computers** (the guide).

    It never calls either computer more private, since both are computers
    the person owns. On a phone (the iPhone app or a phone's browser), which
    cannot be the server, there is no card for itself, so it shows the
    separate server card and the band. The page names no
    model of computer. An install already running when the step opens (left
    mid-way by the bar) is followed again, and pairs when its code arrives.
  - **scan**, on an iPhone whose shell can join (`prePair.canJoinExisting`):
    "Scan your server's code". **Open the camera** opens the connect page's
    scanner (`prePair.joinExisting`, `connect.html#existing`), which reads
    the server's QR line and a paired computer's handoff QR alike. **Find it
    on this network** and **Type the address and code** are the other ways.
  - **looking** searches the network (`prePair.serversOnNetwork`, which is
    `plugin:reach|discover`, a subnet scan, so it works where mDNS does not).
    One server found goes straight to the address form with its address
    filled in. More than one asks "Which server is yours?". None puts
    **Enter address and code** first, and the search runs again every four
    seconds underneath.
  - **address** takes the address and the six-digit code in two text fields.
    One line pasted from `virtues pair` fills both (`splitPasted`), wherever
    it is pasted. **Connect** pairs by address (`prePair.pairByAddress`,
    which calls the reach plugin's `pair`), and `pairing.ts` turns failures
    into sentences.
  - **paired** shows "This Mac is paired with {name}" for a moment. Then
    `pairedByAddress` on the page waits up to a minute for the server to
    answer this device, and goes on to You on a new server, to Your AI on one
    whose AI is not connected, and otherwise to this device's own step. A
    server that never answers reloads into Setup, which says it can't reach
    it.

  Scan, looking, choose and address each have **Back** to the where page. In
  dev, `/onboarding?radio=fake` walks this step in a browser against a
  scripted server (`&nearby=diy` puts one on the fake network, `&nearby=none`
  finds nothing).
- **You** ("Introduce yourself") asks for the assistant's name, what it
  should call you, a home city and a time zone. A city from `cities.ts` sets its own zone; the city
  is guessed until one is saved, from this device's clock or from the zone
  the server already has. The time zone is the app's `Select`. Beside the
  fields, a preview window paints the appearance picked on the server's own
  picture of the background picked and greets you by the name you type.
  Appearance (Light, Dark, Match this device) is the app's `Segmented` and
  calls the same `setTheme` Settings uses, so the steps after this one follow
  it. Background (None, the styles the app draws, each style the server has,
  and each it can download) saves through the background store; its arrow
  keys move focus only, and Space, Enter or a click picks, so passing over a
  style never starts its download, and the latest pick wins. `readStyles`,
  `startDownload` and `downloadNote` live in `lib/backgrounds/controls.ts`,
  shared with `BackgroundPicker.svelte`. The step is done once
  `preferred_name` is saved.
- **Your AI** ("Connect your AI") is required, with no way past. It offers
  three radios:
  - **A Virtues subscription**, checked when the page opens. **Continue to
    checkout** calls `startCheckout`. A server not yet linked to an account
    asks for an email first and sends a link; the person opens it, chooses
    Connect this server, and checkout opens in the browser. **I already have an
    account** signs in to an account that already pays. The page waits up to
    ten minutes for the payment. The sign-in form has Back. Beside the
    choices, "What this choice means" names who answers and the choice's
    limits.
  - **Your ChatGPT plan** mounts `ChatGptPlan.svelte`, the same sign-in
    Settings mounts; Setup draws its **Continue with ChatGPT** in the ways
    (`onbutton`). Only the desktop app can catch OpenAI's redirect, so on
    a phone or in a browser it says to sign in from the Virtues app on the
    Mac.
  - **Your own AI** takes an OpenAI-style chat completions address, a key and,
    behind More options, a chat model name. Saving it carries the app's owner
    proof (`api/owner_proof.rs`), which the app signs with this device's key,
    so the owner never needs a command line for it.

  Switching choices stops a sign-in poll still running, so it cannot open
  checkout under another choice. Once `connect_ai` is done the title follows
  its `via`: "You've set up your subscription", "Your server is using your
  ChatGPT plan", "Your server is using your own AI", or "Your AI is
  connected" for any other way. Saving your own AI shows done at once, even
  if the server's next read lags. A skip the server still keeps against `connect_ai` reads as
  open. Pairing and collecting need no account.
- **The Mac step** depends on the device in hand (`StepMac.svelte`). On the Mac,
  **Collect from this Mac** mints a collector token, installs the collector
  and waits for it to run. Then `MacPermissions.svelte` lists Full Disk
  Access, which Messages and Safari history need, and Accessibility, which is
  optional. macOS has no prompt for either, so each row opens its System
  Settings pane, with the drag tile on a shell that has it, and checks again
  when the window comes back. Continue waits for Full Disk Access, or for
  messages to arrive: the apps you use arrive without it, so they don't
  count. Until then "Go on without Messages and Safari history" is the way
  on, and what Continue waits for is written beside it. In the Windows or
  Linux app, an iPhone or a browser, the step shows a paired Mac's
  permissions as the server knows them, or **Pair a Mac**
  (`PairDevice.svelte`); the Windows or Linux app first says collecting is
  Mac only.
- **The phone step** depends on the device in hand too (`StepPhone.svelte`). On
  the iPhone or iPad, one row each for Location, Health, Microphone, Photo favorites,
  Contacts and Calendar says what it brings and its state in words, with
  **Turn on**. After a refusal the row sends the person to Settings. The
  microphone first shows the same consent Settings asks for, because it
  records everyone in the room. Photo favorites, Contacts and Calendar start sending as
  soon as they are on (`collectSheet`), ahead of the Health backlog. Anywhere
  else the step pairs the phone with `PairDevice.svelte`: a handoff QR when
  this computer's app can make one, and the address and code to type. The
  pairing itself is `DevicePairing`, the one the Sources sheet runs.
- **Chats** ("Import your AI chats") brings history from other assistants.
  For ChatGPT and Claude, **Request export** opens the site's own export
  setting and is remembered on this device, for this pairing (see "Where
  Setup resumes").
  When the zip arrives by email it is dropped anywhere on the page or chosen
  in the file field; the server reads one export at a time, and a second drop
  meanwhile is refused in words without hiding the running import's result.
  "What came in" lists each assistant with the months its chats span, in
  words, and shows nothing before any have. On a computer, Hermes Agent and
  OpenClaw keep their chats locally, and `LocalAgentImport.svelte` finds and
  uploads their databases in the Mac app, or takes the file elsewhere.
  Gemini is left out until the importer has been checked against a real
  Google Takeout export.
- **Connections** ("Add other connections") lists the source catalog less the
  two devices and past chats (`mac`, `ios`, `chat_import`). Each row connects
  the way Sources does (`connectIntent`, `connectDispatch.ts`). Leaving it,
  with Continue or Skip for now, acknowledges `connect_world` and starts the
  setup pass (`startSetupPass`) without waiting on it. A refusal, such as the
  400 a server sends while AI is not connected, is logged and does not stop
  the step.
- **Meet yourself** (`steps/StepMeet.svelte`, the parts in `setup/meet/`)
  is the one place that starts the pass (`POST /api/setup/pass`, which is
  idempotent; Connections no longer does), and reads `GET /api/setup/meet`
  every five seconds while the pass runs. It has four phases over the
  plaster ground, with no SetupBar:
  - **Gate** (`MeetGate`), before a pass that has not started, when
    `GET /api/setup/readiness` (`api::setup_ready`) says fewer than three of
    the last seven days have enough for a page, or nothing has come from an
    iPhone. It names the sources the server has and a row for each that
    would add the most (iPhone, mail, bank), never a count. **Continue with
    what's here** starts the pass. **Skip for now** enters the app and
    records the skip on the device; the app shell's `MeetReadyNotice` then
    asks readiness every five minutes, starts the pass once there is
    enough, and says when Meet yourself is ready.
  - **Wait** (`MeetWait`) while the pass composes: on a server with the
    compose step, until `compose.state` is `done` or `skipped`; on an older
    one, until a day is written. It lists the pass's steps in order with the
    newest written day and the next, and a ring per source (`MeetRings`)
    that says reading or read, with no number. "Open Virtues now" leaves.
  - **Wall** (`MeetWall`): glass cards on one draggable plane, one column
    below 900px. Every line a model wrote stands beside its record.
    "Meet yourself" is in the middle with `now_line` and its records as
    chips (`now_receipts`, resolved in code from the sentence's citations:
    a day page, or a thread's evidence), `always_line`, and the first read
    below. There is no day strip. The left side is the week as pictures
    read in code (`api::setup_wall`): the calendar as blocks a day
    (`wall.week`), who you talked with and their latest message
    (`wall.talked`), `wall.sleep`, the hours you write as shade
    (`wall.hours`), named places, coming up, and a card for what the server
    can't see until an iPhone sends. The right side is the threads with
    their evidence, the skill's discoveries that name a record, the quote,
    favorites, `compose.years` and the findings. Welcome's answer orders
    each side (`WEEK_ORDER`, `REST_ORDER`), and one empty side gives its
    room to the other. **Get started** goes to the threads, or reads
    **Open Virtues** when there are none.
  - **Threads** (`MeetThreads`): a checkbox per suggestion. A checked one
    shows its first tasks, each kept until unchecked. **Start and open
    Virtues** accepts each checked suggestion with its kept `task_ids` and
    enters on `/threads`; **Not now** enters on `/chat`.

  The server side is `api::setup_meet`: `wall()` reads existing tables with
  no model call, `compose()` first reads the longer history in code
  (`read_years`, kept on the row because it reads years of rows) and then
  makes the pass's one Standard call for the two sentences, the first read,
  the quote and first tasks, and `discover()` runs the
  `meet-yourself` skill once (at least five written days, and its $0.40 run
  limit must fit under the pass's $10, which counts the skill's calls by run
  id). Code checks every part the model writes before it is stored. The
  page shows no counts, percentages or tallies. **Open Virtues** and every
  card release the app's gate first, so a link into a day page does not
  bounce back here. The page draws only once the step is reachable, so a
  typed `/onboarding/meet` does not start the pass on a server with little
  to read. A server without the pass gets "Welcome home" and **Open
  Virtues**.

### A device that has just paired

The connect page sends a phone to `/onboarding?paired` once it pairs, and an
older shell's `/onboarding/connections` is read the same way. Pairing by
address inside Setup goes through the same decision. Setup then opens this
device's own step (`OWN_STEP`: the phone step on a phone, the Mac step
elsewhere). On a new server that step is not reachable yet, so Setup goes on
to the first step still open.

A device joins a Setup when another app of yours (a phone or a computer) is
already paired to the server (`joinsSetup`). Then the device's own step is
its whole Setup: it ends on "This device is set up" with **Open Virtues**,
because Meet yourself belongs to the device running the owner's Setup. While
You or Your AI is still open there, the joining device waits on "Setup is
open on another device", with **Check again** and "Set up on this device
instead", so two devices never edit the names at once. Its close does not
release the server's gate, which would let the other device skip Meet
yourself. It records that it finished its own step, and the app's gate
(`(app)/+layout.ts`, `joinedDone`) lets this device alone in. A Welcome answer
the joining device picked before it paired is dropped, so it never replaces
the owner's.

The first app after Start over runs Setup itself, since Start over unpaired
every device, even though You and Your AI stay done.

### Running it again from Settings

Settings' "Run the introduction again" reopens the server's Setup and opens
`/onboarding/welcome?replay`. The walk then shows every step in order, done or
not, except Server (`nextStep` in `routing.ts`), and closes the server's Setup
at the end on whichever device runs it.

### A server too old for this app

A server whose `api_version` is below `MIN_BOX_API` (`$lib/boxApi.ts`) goes to
"Your server needs an update" (`/server-update`) before Setup starts, from the
(onboarding) layout, or right after pairing by address.

### Where Setup resumes

Setup stores no resume position. It works it out from each step's status,
and most statuses are read from real rows: the server's getting-started
steps, the profile, the device list, stream health and chat history. The getting-started steps are `STEP_IDS` in
`virtues-core/src/api/getting_started.rs`; Setup reads `introductions` (You),
`connect_ai` (Your AI) and `connect_world` (Connections). `STEP_IDS` still
lists `timeline` and `interview` so older apps find every step they know.

The rest is stored in localStorage, on this device only, one record per
pairing (`setup/memory.ts`). A record is keyed by the id the server gave this
device when it paired (`virtues-setup:<device id>`), so pairing another
server, pairing again, or Start over, which revokes every device, starts with
nothing remembered. What this device did before it had a server is in
`virtues-setup:unpaired`, which its first pairing takes over. Start over
(`ReopenSection.svelte`) and forgetting the server (`prePair.startOver`) drop
every record. A record holds:

- `passed`, the steps this device moved past, by Skip or by Continue. It
  decides when Welcome and Meet yourself are done, and when an optional step
  is set aside ("Not now").
- `continued`, the steps of those that it left by Continue. It makes the Mac,
  the phone and Chats done before their first rows arrive, and decides
  whether the Setup bar says "Connected" or "Not now" for Connections.
- `joined` and `joinedDone`, for a device that joined a Setup under way on
  another device (above).
- `replay`, while Settings' walk runs.
- `exportsAsked`, when this device asked ChatGPT or Claude for an export
  (`StepChats.svelte`). It decides what a site's row says, and lets Chats
  offer Continue before the export arrives.

`virtues-setup-start-with` holds Welcome's answer while no server has taken
it, and `virtues-setup-start-with-blind` marks one picked before this device
paired, which waits until Setup knows whether this device joined. Both are
removed once a server saves the answer.

Losing a record only shows those steps again, as still to do or set aside,
and "Request export" again. Losing Welcome's answer loses it only if it was
picked before pairing.

Chats is also set aside once Connections is done, because then Setup got
past that point on another device, or before Chats existed.

Forward is strict and backward is free: a step can be entered only while
every step before it is settled. A step in the URL that cannot be entered yet
goes to the first step still to do. In a dev build every step opens from the
list of steps (`OPEN_EVERY_STEP`), so each page can be checked on its own;
a release build and the tests keep the rule. `/onboarding` alone lands on the
first step still open, else the first one set aside, else the plain close. A
step set aside is done later elsewhere: the Mac and the phone from Devices,
Chats and Connections from Sources.

When the server does not answer, Setup shows "Couldn't reach your server"
with **Try again**, and, on the app's own copy, **See what's wrong**, which
opens `/reconnect`.

The app gate (`apps/web/src/routes/(app)/+layout.ts`) redirects to
`/onboarding` on `onboarding_status` only: when it is `onboarding`, or when it
is not `active` and `onboarding_complete` is false. Setup's close releases
the gate by setting `active` (`skipOnboarding(true)`) when it is not already,
and says so with a way to try again when the server refuses.

There is no `/setup` route, and no letter route: the letter is a default page
(`/page/<id>`), listed in Pages.

### `/api/setup/state` (`api/box_status.rs::compute_setup_state`, public)

```
setup:               claimed · account · network
setup_complete:      claimed
onboarding:          device_named · device_collecting · first_source ·
                     living_source · first_device · first_phone ·
                     chat_imported · remote_access · first_sync ·
                     narrative_identity_ready
onboarding_complete: first_source OR device_collecting
onboarding_status:   new | onboarding | active   (app_user_profile)
```

`setup_complete` uses a positive allow-list, currently `claimed` alone, so a
new step does not block the gate unless someone adds it. `account` is not
required, because the server is the owner's own. `network` is not required:
the user cannot act on it, and it goes false on any brief network drop.

Every signal is derived from existing rows, and there is no wizard-progress
table, so the state survives reinstalls, restores and changes made elsewhere:
claimed = unrevoked device rows · account = the subscription link in the vault
· network = a primary IP · first_source = an active non-device credential ·
remote_access = the iroh endpoint is homed on the relay (or reachable on the
LAN with the relay switched off) · first_sync = a successful applet run ·
narrative_identity_ready = the narrative-identity article exists in
`wiki_articles`.

`compute_setup_state` counts the loopback console device row as claimed, while
`pair::paired_device_count` excludes it. The questions differ: "is there any
session here" versus "did a human bring a device". Counting the console row
in `paired_device_count` would make a fresh server report itself claimed from
the moment it starts.

`make dev` sets `VIRTUES_DEV_SKIP_SETUP=1` to mark every setup step done.
Never set it in production.

### The setup pass (`api/setup_pass.rs`)

`POST /api/setup/pass` starts a one-time pass and is idempotent; it refuses
with 400 while AI is not connected. Leaving Connections calls it, and Meet
yourself calls it again. The pass:

1. waits a few minutes at most (`SETTLE_LIMIT`) for the last 30 days to stop
   arriving, because devices paired a moment ago are still sending them;
2. matches people across contacts, calendar and mail from 90 days back to 30
   ahead;
3. asks once for thread suggestions over the last 30 days
   (`api/thread_suggestions.rs`, table `app_thread_suggestions`), in one
   list;
4. writes each of the last 7 finished days, oldest first, through the
   nightly chain. A day with too little in it gets no page, and a day that
   already has a page keeps it.

Where the pass is lives in rows (`app_user_profile.setup_pass_started_at`,
`setup_pass_suggested_at`, and one `app_setup_pass_days` row per day), and
every step can run twice without doing its work twice, so a pass stopped by a
restart carries on at the next start. `GET /api/setup/meet` reads those rows,
the day pages, the findings and the open suggestions. The findings
(`api/findings.rs`) are code with no model: each compares two groups of the
person's own nights and is shown only when the gap is clear. That read
returns no count or tally, because a person in recovery reads the same page.
The AI spend goes to the wallet like any other background call.

---

## Network edge cases

| Situation | Behavior |
|---|---|
| **Client-isolated wifi** (offices, hotels) | The SSH session the install ran in is the transport. The handoff prints `ssh -L 8000:localhost:8000 user@server` and "give the app this address: http://localhost:8000", with port 18000 as the fallback when 8000 is busy. The app pairs through the forward. A browser opened at the forwarded address arrives over loopback TCP, which an installed server treats like any unpaired device; a browser uses `ssh -L 8000:/run/virtues/console.sock` instead, which is the owner for a login in `virtues-console` (`console_socket.rs`). |
| **Nobody pairs within 90 seconds** | `virtues pair` (`wait_for_new_device`) prints a hint that the network may block device-to-device traffic: the forward recipe over SSH, otherwise a hotspot or a network you control. |
| **The app's search finds nothing** | Server falls back to address and code. Every printed handoff lists the raw LAN IP beside the mDNS name. |
| **Server set up in one place and moved** | Reachability is assessed wherever the server runs. Setup never depends on inbound reachability; remote access is the server dialing out to the relay. |
| **Two servers on one LAN** | mDNS adds a suffix, and the CLI prints the server's actual name. Before an owner, each server's number ("Virtues 4812") appears in the app's list, so the four digits tell them apart. |

---

## CLI surface

Three human verbs:

| Verb | Question it answers |
|---|---|
| `virtues pair` (aliases `login`, `link`) | *Connect a device.* Prints the code, how long it lasts, the QR code and the addresses, then waits for a device (`--no-wait` to exit at once). |
| `virtues status` | *How is it.* The server's state; `--json` for pasting into a support thread. |
| `virtues doctor` | *What is wrong.* Inference, Reach, Data disk and Diagnostics sections, then one summary line. It never binds the iroh endpoint and treats the database as optional, so it still answers when other parts are broken. Every issue names a command that fixes it, and the exit code is 1 on an error. |

Everything else is plumbing or admin: `init` (hidden, run by the installer),
`device`, `migrate`, `backup`/`restore`, `volumes`, `upgrade`,
`prepare`/`activate`, `rollback`, `channel`, `reindex`, `configure-inference`,
`uninstall`. `subscribe` and `account-login` remain as hidden commands, and
`reset --keep-data` (hidden) revokes devices so setup opens again. See
[recovery.md](recovery.md) for the operator runbook.

**Wrong-user self-correction:** on an installed server, commands that touch
the database re-exec as the `virtues` service user, because Postgres uses
Unix-socket peer auth and the login user has no role. Permanent Postgres auth
errors fail fast with the `sudo -u virtues` hint.

---

## Paths ruled out

Do not rebuild one of these without first addressing why it failed.

- **Setup in a browser.** A browser can reach the server but cannot pair,
  because pairing stores an iroh key that a browser tab cannot hold. A browser
  flow leaves the user one step from the end.
- **A pairing link in the install output.** Same reason. The output points to
  the app download instead.
- **A codename for the server.** A two-word name ("Quaint Tern") meant nothing
  to testers. Before an owner the server goes by a number; after, by the
  owner's name.
- **Setup without a terminal** (Bluetooth provisioning, a setup hotspot, an
  on-server screen). Built for the hardware Virtues no longer sells and
  removed with it. The reasoning is in
  [onboarding-paradigm.md](../archive/onboarding-paradigm.md).

---

## Open questions

The DIY plan's open decisions are the current list: whether the installer
keeps renaming the machine to `virtues`, and where chapters live
([onboarding-diy-plan.md](../plan/onboarding-diy-plan.md#open-decisions)).
Also open:

1. **Windows and Linux on their own copy.** Until they carry the app
   themselves, they pair on `connect.html` and keep its duplicate pairing
   code.
2. **Drop-off visibility versus privacy.** With no telemetry we never learn
   where setup loses people. Decide: nothing, or an explicit opt-in at the end.
