# Onboarding and setup

> **Order of authority:**
>
> 1. [onboarding-diy-plan.md](../plan/onboarding-diy-plan.md): the current
>    design, for a person who installs the server on their own always-on
>    machine and then connects the app to it.
> 2. The code. Server: `virtues-core/src/main.rs` (`print_link_output`),
>    `cli/link.rs`, `api/pair.rs`, `maintenance/pair_rotator.rs`,
>    `api/box_status.rs`, `api/getting_started.rs`, `api/setup_pass.rs`,
>    `api/setup_meet.rs`. App: `apps/web/src/routes/(onboarding)/onboarding/`,
>    `apps/web/src/lib/components/setup/`,
>    `apps/web/src-tauri/ui/connect.html`.
> 3. This file: the rules Setup follows and what is built.

Virtues sells no hardware. Setup has one path: install the server from a
terminal, then pair the app with the code the install prints. Every
user-facing string says "server"; code identifiers still say box.

---

## Four rules the design follows

1. **The server's half of setup happens in a shell.** A person who ran
   `curl virtues.com/sh` is already in one, so the install ends there with a
   code to type into the app. Someone who opens the app first meets Setup's
   "Where should Virtues run?" page, which shows the same command.

2. **The app handles onboarding and the CLI handles infrastructure.** One
   setup state lives on the server (`/api/setup/state`), and both the app and
   `virtues status` read it. The CLI never runs an account, billing or OAuth
   flow, because a terminal is a poor interface for those.

3. **The transport used for setup is separate from long-term reachability.**
   Pairing needs the device and the server to reach each other once, on the
   local network or through an SSH forward. Remote reachability (iroh over
   the Virtues relay) is reported after setup. Overlays and VPNs are never
   mentioned during setup.

4. **Auto-enable nothing, auto-notice everything.** Virtues never installs,
   configures or recommends a transport, and it detects the ones that exist.
   The SSH session the install ran in becomes the `ssh -L` hint in the
   handoff. A user-run overlay (Tailscale, WireGuard) becomes "Available via
   your own network" in the network summary (`net_check.rs`, `detect_byo`).
   Network detail is shown in steps: nothing during the installer's
   preflight, the SSH hint in the handoff, a hint after 90 seconds in which
   nobody paired, and full detail in `virtues doctor`. The **headline is a
   weather report**: it states a fact about the network and never instructs,
   blames or says "wait". Instructions belong to the guidance, which only
   `virtues doctor` prints. Network state never blocks the person from
   moving forward.

---

## Installing the server

`curl -sSL https://virtues.com/sh | sudo sh` runs the installer
(`tools/virtues-installer/src/flow.rs`). It ends by running
`virtues pair --no-wait` as the service user (`print_pairing` in
`platform/mod.rs`), which prints the handoff (`print_link_output`):

- "Your server is ready", the downloads link, and the 6-digit code with how
  many minutes it lasts;
- a terminal QR code of the line `http://<LAN IP>:8000   123 456`;
- over SSH, the `ssh -L` forward recipe (`cli/link.rs`, `ssh_handoff_block`);
- every address the server answers on, each followed by the code, to paste
  into the app when its search finds nothing.

Rules for the handoff:

- **It never prints a pairing URL.** A browser cannot pair, because the
  credential is an allowlisted iroh key and a browser tab has none.
  `POST /api/pair/consume` accepts only the app, sensor, CLI and agent kinds,
  and the `/pair` page only explains this. The test
  `handoff_block_offers_no_browser_pair_link` in `cli/link.rs` enforces it.
- **The QR uses the raw LAN IP** (`forward_host`), because phone cameras
  resolve `.local` names unreliably.
- **The QR carries the same short-lived code as the printed line and never a
  key.**

The installer targets Linux. The app can also install the server on the Mac
it runs on (`apps/web/src-tauri/src/server_install.rs`); what remains for a
server on a Mac is in [macos-server-plan.md](../plan/macos-server-plan.md).

---

## The pair code

`api/pair.rs` and `maintenance/pair_rotator.rs`. The code is six digits,
shown `123 456`, because a person types what they read.

- **While the server is unclaimed** there is one standing code. It pairs one
  device and is then used up. The rotator mints a new one every 15 minutes
  (`STANDING_ROTATE_INTERVAL_MIN`) and the old one stays valid for 5 more
  (`STANDING_GRACE_MIN`), so a code read just before a rotation does not
  expire while it is typed.
- **At the first pairing every standing code is expired**
  (`expire_standing_codes`). A code that stays live on a claimed server is a
  permanent password anyone on the network can guess at. The rotator keeps
  running, so a server reset to unclaimed gets a code again.
- **After that**, `virtues pair` and `virtues device add` mint a one-time
  code that lasts 30 minutes (`CLI_REDEEM_TTL_MIN`); `cli_pair_code` picks
  between the two. Codes minted inside the app last 5 minutes
  (`AUTHORIZED_REDEEM_TTL_MIN`).
- **Codes are stored hashed.** Only `SHA-256(code)` is matched. The standing
  code's raw value is also stored encrypted so `virtues pair` on the server
  can print it. It is never served over the network.
- **Guessing is limited per source IP**: 10 consume attempts per 30 minutes
  (`middleware/rate_limit.rs`). There is no server-wide lockout, because
  that would let anyone on the network lock the owner out.
- **Claimed means a human brought a device.** `pair::paired_device_count`
  and `pair::is_unclaimed` exclude the loopback console row and agent
  devices. `is_unclaimed` returns false on a database error, because a
  claimed server wrongly treated as unclaimed would hand out a standing
  code.
- **After a typed code, the app shows the server's fingerprint** to compare
  with the one `virtues pair` printed, with "It doesn't match", which
  forgets that server.

Before an owner exists the server calls itself by a number from its
machine-id ("Virtues 4812", `codename::box_number`). After pairing it goes
by the owner's name ("Nick's server", `identity::box_label`). There is no
naming step.

---

## The connect page

`apps/web/src-tauri/ui/connect.html` is compiled into the app binary and
served ahead of any OTA overlay or baked web assets, so a stale web bundle
can never replace it. It is plain HTML with no build step, because it draws
before the SPA exists.

| Device | Unpaired | Paired |
|---|---|---|
| Mac | `/onboarding` from its own baked copy | its own copy; `/reconnect` when the server refuses or does not answer |
| iPhone | `/onboarding` from its own baked copy; `connect.html#existing` only for the QR scanner | `connect.html`, which sends it on to its server |
| Windows, Linux | `connect.html`: network search, address and code, pairing | the server's copy of the app through the loopback, or `connect.html#reset` / `#unreachable` |
| Android | `connect.html` | `connect.html` |

- The scanner (`#existing`) accepts the server's QR line, which it pairs by
  address, and a paired computer's handoff QR
  (`plugin:reach|pair_handoff_accept`). After a phone pairs it opens
  `/onboarding?paired`.
- `connect.html` keeps its own copy of the pasted-line split and the error
  wording from `setup/pairing.ts`, and copies its look by hand from
  `themes.css`, because it loads nothing. A change to either must be made in
  both places until Windows and Linux carry their own copy of the app (dated
  TODO in `pairing.ts`).
- The reconnect screen (`recovery/reconnect.svelte.ts`, route `/reconnect`)
  runs from the device's own copy and tells apart four cases: the server is
  back, the server refuses this device, this device is offline, and no
  answer. It checks the device's own pairing first, since a missing or
  unreadable key is fixed only on the device.

---

## Setup

**Setup is one linear flow** at `/onboarding/[[step]]`, and it is the only
place any of its steps runs. The app has no Setup tab, rail tile or drawer
row, and there is no `/setup` route. The order is `orderFor` in
`apps/web/src/lib/components/setup/setup.svelte.ts`:

```
Welcome → Server → Look → Your AI → this device → the other device
        → Your accounts → Your AI chats → Meet the assistant → Meet yourself → app
```

A computer with no server first chooses between two paths on Welcome. "Install
Virtues" is the order above. "Connect to my server" is "Pair this Mac":
Server opens on finding the server (`/onboarding/server?connect`), and once
paired the device goes on to its own step when it joined a Setup, or to the
first step still open on a new server. Both pages of that path are the page
alone, with "1 of 2" and "2 of 2" along the top.

On a phone the phone step comes before the Mac, because it is the device in
hand. Server, Your AI and Meet the assistant have no way past, and Meet
yourself cannot be set aside. Meet yourself is the close: its "Open
Virtues" goes into the app. The two device steps and Your AI chats offer
Skip for now, and Your accounts goes on by Continue with nothing
connected.

| Step id | Label | Component (`steps/`) | Done when |
|---|---|---|---|
| `welcome` | Welcome | `StepWelcome` | this device moved past it, or the server is no longer fresh |
| `server` | Server | `StepServer` | this device has a server |
| `look` | Look | `StepLook` | this device moved past it, or a device step is settled |
| `ai` | Your AI | `StepAi` | the server's `connect_ai` step is done |
| `mac` | This Mac, or Your Mac | `StepMac` | messages, browsing or app sessions are arriving, or this device left by Continue |
| `phone` | This iPhone, This iPad, or Your phone | `StepPhone` | locations, Health, recordings or photos are arriving, or this device left by Continue |
| `more` | Your accounts | `StepMore` | the server's `connect_world` step is acknowledged |
| `chats` | Your AI chats | `StepChats` | chat history has arrived, or this device left by Continue |
| `names` | Meet Ada (the assistant's name) | `StepNames` | the server's `introductions` step is done |
| `meet` | Meet yourself | `StepMeet` | this device went on from it into the app |

Why this order: Your AI comes before the devices because everything after
it sends data the server's AI reads as it arrives, and the setup pass needs
AI. The devices, accounts and chats come next, so the setup pass reads
whatever they bring in. A chat export arrives by email, sometimes days
later, so Your AI chats only asks for it. You meet the assistant last,
right before it reads your week: its button is "Read my week". Until then
the steps use the server's assistant name, Ada on a new server.

`/onboarding/subscription` redirects to `/onboarding/ai` (`renamedStep()`),
so a bookmark or an older shell still opens the step.

The founder's letter is not a step and Setup does not link it. A standing
code lasts 20 minutes at most (`STANDING_TTL_MIN`), so nothing may stand
between opening the app and pairing. The letter is a default page every
server makes once (`api/default_pages.rs`) and waits in Pages.

### How the pages look

Setup's window is the app's: the desk, and a page standing on it with the
window's air around it. From Server to the devices, Setup's sidebar
(`SetupSide.svelte`) stands on the desk to the page's left, listing those
steps in three groups: "Set up" (Server, Look, Your AI), "Bring in your
life" (the devices, Your accounts, Your AI chats), and Meet the assistant
alone with no heading, its icon the ∴. Beside each step behind you is what
was said there. The step on screen is one fill that glides from row to row.
Welcome and Meet yourself's gate and wait fill the window; Welcome home
stands on the page with "Setup" along its top. `StepFrame.svelte` lays out
each page and `setup.css` draws it on the app's theme tokens, light or dark,
Welcome included. The recovery
screens use the same frame. The rules:

- A step opens with its title, then its sentence, then the rest rising in
  40ms apart (`setup.css`). The ways on do not move.
- The ways on stand at the page's bottom right, in reading order with the
  main one last, and stay in view while the step scrolls. Back comes first
  on every step that has one before it. Continue is in one place on every
  step and Tab reaches it last.
- On a narrow window the sidebar goes, and the page's header names the step
  and how far along its group is ("Setup › Look 3 of 4").
- Under a coarse pointer every control reaches 44px and field text is 16px,
  so iOS does not zoom into a field. The exception is a `TextAction inline`
  inside a sentence, which keeps the line's height so it does not take taps
  meant for the lines around it.
- Arriving on a step moves focus to its heading. The sidebar's rows are
  plain buttons, with `aria-current="step"` on the current one. A later step
  that can't be entered yet is text, never a button.
- A step left by Continue records it (`setup.pass(id, 'continued')`), so a
  device set up here counts as done before its first rows arrive. Skip
  records a plain pass.

### The steps

- **Welcome**, on a computer with no server, first asks "How do you want to
  start?" with two rows: **Connect to my server** (Recommended) and
  **Install Virtues**, which goes on to the question and whose Back returns
  to the rows. The opening plays into the first of them on screen. A phone
  opens on pairing instead.
- **Welcome** asks "What brings you here?" with five optional answers
  (`$lib/settings/startWith`) beside an invented example week
  (`welcome/life.ts`). The answer is the profile's `start_with`. It sets what
  the person sees first and is kept out of the assistant's prompt. A pick
  made before pairing waits on the device until a server takes it; after
  that the server's copy, which Settings changes, is the answer. Welcome is
  the landing step only while the server is fresh (the devices, Your
  accounts and Meet the assistant all open), never on a device that joins a
  Setup, and stays reachable from the list.
- **Server** runs only on a device that has no server yet and carries the
  app itself: the iPhone and the Mac (`prepair.svelte.ts`). It opens on
  "Where should Virtues run?" with two cards: **A separate server**
  (Recommended, with the install command) and **This Mac, for now** ("The
  quickest start", with what sleep does to a server there as a plain fact,
  **Install on this Mac** and a choice between the released and the early
  build). A phone is never shown Where, the install page or Welcome's two
  ways to start, since it can never be the server. It opens on finding the
  server, and **I don't have a server yet** goes to "Virtues starts on a
  computer": three steps (send the link, set Virtues up on the computer,
  scan the code at its Add your phone), **Send the link** (the share sheet
  with virtues.com/downloads, else a copy), and a network search every few
  seconds that turns the main button into **Connect** once a server shows
  up. **Find my server** scans the QR on an iPhone, or searches the
  network (`plugin:reach|discover`, a subnet scan, so it works where mDNS
  does not) and falls back to typing the address and code. One line pasted
  from `virtues pair` fills both fields (`splitPasted`). Rules:
  - The install page puts the command above three numbered steps: open a
    terminal, paste the line and type the login password when asked, then
    leave it running and enter the code it shows through **Find my
    server**. A side note, "No mini computer yet?", links the recommended
    servers and, where this device can run the server, offers **Start on
    this Mac instead**, which goes back to Where with that card picked.
  - The page never calls either computer more private, since the person owns
    both.
  - The page names no model of computer.
  - When the search finds nothing, the address form comes first, because
    some networks block the search while the server is right there. One
    server found goes straight to its code. More than one asks "Which
    server is yours?": a pick-one list of each name, address and whether it
    is set up, with the first picked and **Continue**. The search keeps
    running while the list shows, and a server that turns up joins at the
    end.
  - On a device that is already paired the page says so and offers
    **Continue**.
  - The sidebar's **Connect to my server instead** switches to the connect
    path, as Welcome's first row does. On that path the sidebar goes, and
    Back from finding the server returns to Welcome's two rows.
  - The code is six boxes over one field, on the same page as the address.
    The page pairs once the code is complete and the address is there. After
    a typed code, the server's fingerprint comes up under the code, to
    compare with the one printed beside it, with **They match** and **They
    don't match**. **They match** gathers the six digits into the ∴ where
    the code was. The ∴ waits there while the server answers, then flies to
    the sidebar's own ∴ as the window opens around the next step. With
    reduced motion, or on a window too narrow for the sidebar, it goes on
    without the flight.
  - In dev, `/onboarding?radio=fake` walks this step in a browser against a
    scripted server, which returns an invented fingerprint so the walk
    reaches the check. `&nearby=diy` puts one server on its network,
    `&nearby=two` two.
- **Look** asks for the appearance, the background and, on a desktop, the
  sidebar or tabs on top, beside a picture of the app in what was picked.
  Appearance calls the same `setTheme` Settings uses. The backgrounds run
  Gradients, Watercolors, the other styles, the ones to download, then
  None. In the background picker, arrow keys move focus only and Space,
  Enter or a click picks, so passing over a style never starts its
  download. Under it the eight gradients are round swatches in a radio
  group, dimmed until Gradients is the background; a swatch picks its
  gradient (`gradients/<id>`), and the arrows pick too, since a gradient
  downloads nothing. While Look is open with a gradient on, the window
  draws it behind the sidebar and the page, and the page turns to the
  app's glass (`--lq-fill`), so a glass setting of off keeps it solid.
  Nothing is required, and the step is done once this device moves past
  it.
- **Your AI** is required, with no way past. It offers a Virtues
  subscription (checkout opens in the browser after the server is linked to
  an account by an emailed link), the person's ChatGPT plan
  (`ChatGptPlan.svelte`; only the desktop app can catch the redirect, so
  elsewhere it says to sign in from the Mac app), or their own AI (an
  OpenAI-style chat completions address and key, saved with the app's owner
  proof). Switching choices stops a sign-in poll still running, so it cannot
  open checkout under another choice. Pairing and collecting need no
  account.
- **The Mac step** on the Mac mints a collector token, installs the
  collector, then lists Full Disk Access (needed for Messages and Safari
  history) and Accessibility (optional) in `MacPermissions.svelte`. macOS
  has no prompt for either, so each row opens its System Settings pane.
  Continue waits for Full Disk Access or for messages to arrive, and "Go on
  without Messages and Safari history" is the other way on. On any other
  device the step shows a paired Mac's permissions or **Pair a Mac**
  (`PairDevice.svelte`).
- **The phone step** on the iPhone or iPad has one row each for Location,
  Health, Microphone, Photo favorites, Contacts and Calendar, each with what
  it brings and its state in words. The microphone first shows the same
  consent Settings asks for, because it records everyone in the room. On any
  other device the step pairs the phone with `PairDevice.svelte`.
- **Your AI chats** imports history from other assistants. ChatGPT and Claude get
  **Request export**, which opens the site's own export setting; the zip is
  dropped on the page when it arrives. The server reads one export at a
  time, and a second drop meanwhile is refused in words. Hermes Agent and
  OpenClaw databases are found by `LocalAgentImport.svelte` in the Mac app.
  Gemini is left out until the importer has been checked against a real
  Google Takeout export.
- **Your accounts** lists the source catalog less the two devices and past
  chats, in two columns (one on a narrow page). Pill tabs sort it into
  Accounts, Meetings, Bookmarks and Data downloads, and a tab shows only
  when the catalog has a source of that kind (`kindOf` in
  `StepMore.svelte`); with one kind there are no tabs. Each row connects
  the way Sources does (`connectDispatch.ts`). Its Continue acknowledges
  `connect_world` and goes on to Your AI chats.
- **Meet the assistant** (`StepNames.svelte`, titled with the assistant's
  name, "Meet Ada") asks for the assistant's name first, then what it should
  call the person, a home city and a time zone. Beside them, "What Ada says
  first" shows the assistant's first line with the name in it. A field
  nobody has saved yet is filled from `GET /api/setup/guesses`
  (`api/setup_guess.rs`): the name on the mail the person sends most over
  the last year, else the profile's full name, and the home city from the
  place their nights are spent, named from the server's own map tiles. A
  line under the field says where a guess came from ("From the mail you
  send", "From your phone's places") until it is edited. There is no voice
  picker: the voices on hand are licensed for non-commercial use only.
  **Read my week** saves them and goes on to Meet yourself. The step is
  done once `preferred_name` is saved.
- **Meet yourself** (`StepMeet.svelte`, parts in `setup/meet/`) starts the
  setup pass and reads `GET /api/setup/meet` every five seconds while it
  runs. Its phases:
  - **Gate** (`MeetGate`), when `GET /api/setup/readiness` says fewer than
    three of the last seven days have enough for a page, or nothing has come
    from an iPhone. It names the sources the server has and the ones that
    would add the most, never a count. **Skip for now** enters the app, and
    `MeetReadyNotice` then asks readiness every five minutes, starts the
    pass once there is enough, and says when Meet yourself is ready.
  - **Reading your last week** (`MeetWait`): a dot per record of the week
    in its day's column, at its time of day, coming out of the ∴. When a
    day is written its dots settle onto that day's line and its title
    appears. The counts under the week are the true totals. "Open Virtues
    now" leaves, and the pass keeps going.
  - **Into the app**: once the week is composed, Setup opens the app on
    Welcome's answer's page (`answerPage.ts`): **days** opens the lead day's
    own page; **numbers**, **insights**, **threads** and **ownership** open
    `/welcome` (`WelcomeView`, drawing `MeetHome`). An answer with nothing to
    show falls to the next that has something, in that order. Your server
    suggests no projects, so **threads** always falls through. The app
    covers that page once with "Welcome home", the person's name and a line
    that names the page (`WelcomeHome.svelte`), which a click, a key or
    about two seconds takes away. If the person left early, `MeetReadyNotice` says "Your week is
    ready" once it is, except on `/welcome` itself.

  Rules for Meet yourself:
  - **The page's only counts are the records the reading drew**: messages,
    events, places and heart readings (`wall.reading`). It shows no
    percentage, streak or tally of a habit, because a person in recovery
    reads the same page.
  - Code checks every part the model writes before it is stored.
  - **Open Virtues** and every card release the app's gate first, so a link
    into a day page does not bounce back.
  - The page draws only once the step is reachable, so a typed
    `/onboarding/meet` does not start the pass on a server with little to
    read.

### A device that has just paired

Setup opens the device's own step (`OWN_STEP`: the phone step on a phone, the
Mac step elsewhere) after `/onboarding?paired` or a pairing by address. On a
new server that step is not reachable yet, so Setup goes to the first step
still open.

A device joins a Setup when another app of the same person is already paired
(`joinsSetup`). Rules for a joining device:

- Its own step is its whole Setup, because Meet yourself belongs to the
  device running the owner's Setup. It ends on "This Mac is paired" (named
  for the device), which lists the server's address, the other devices
  already paired and the assistant's name above **Open Virtues**.
- While Your AI is still open, it waits on "Setup is open on another
  device", because its own step comes after Your AI. It never waits on Meet
  the assistant, which comes near the end of the owner's Setup and is not
  part of a joining device's.
- Its close does not release the server's gate, which would let the other
  device skip Meet yourself. The app's gate (`(app)/+layout.ts`,
  `joinedDone`) lets this device alone in.
- A Welcome answer it picked before pairing is dropped, so it never replaces
  the owner's.

The first app after Start over runs Setup itself, since Start over unpaired
every device.

### Running it again from Settings

"Run the introduction again" opens `/onboarding/welcome?replay`. The walk
shows every step in order except Server (`nextStep` in `routing.ts`) and
closes the server's Setup at the end.

### A server too old for this app

A server whose `api_version` is below `MIN_BOX_API` (`$lib/boxApi.ts`) goes
to "Your server needs an update" (`/server-update`) before Setup starts, or
right after pairing by address.

### Where Setup resumes

**Setup stores no resume position.** It works it out from each step's
status, and most statuses come from real rows: the server's getting-started
steps (`STEP_IDS` in `api/getting_started.rs`; Setup reads `introductions`,
`connect_ai` and `connect_world`), the profile, the device list, stream
health and chat history. `STEP_IDS` still lists `timeline` and `interview` so
older apps find every step they know.

The rest is in localStorage on the device, one record per pairing
(`setup/memory.ts`), keyed by the id the server gave the device
(`virtues-setup:<device id>`). Pairing another server, pairing again, or
Start over begins with nothing remembered. A record contains `passed`,
`continued`, `joined`, `joinedDone`, `replay` and `exportsAsked`. Losing a
record only shows those steps again.

- **Forward is strict and backward is free.** A step can be entered only
  while every step before it is settled, and a URL for a later step goes to
  the first step still to do. A dev build opens every step from the list
  (`OPEN_EVERY_STEP`); a release build and the tests keep the rule.
- A step set aside is done later elsewhere: the Mac and the phone from
  Devices, Your accounts and Your AI chats from Sources.
- Your AI chats is set aside once Meet the assistant after it is done.
- When the server does not answer, Setup shows "Couldn't reach your server"
  with **Try again**.
- **The app gate** (`(app)/+layout.ts`) redirects to `/onboarding` on
  `onboarding_status` only: when it is `onboarding`, or when it is not
  `active` and `onboarding_complete` is false. Setup's close sets `active`
  (`skipOnboarding(true)`).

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

- **`setup_complete` uses a positive allow-list**, currently `claimed` alone,
  so a new step does not block the gate unless someone adds it. `account` is
  not required, because the server is the owner's own. `network` is not
  required, because the person cannot act on it and it goes false on any
  brief drop.
- **Every signal is derived from existing rows. There is no wizard-progress
  table**, so the state survives reinstalls, restores and changes made
  elsewhere.
- **`compute_setup_state` counts the loopback console device row as claimed
  and `pair::paired_device_count` excludes it.** Counting it in
  `paired_device_count` would make a fresh server report itself claimed from
  the moment it starts.
- **`make dev` sets `VIRTUES_DEV_SKIP_SETUP=1`** to mark every setup step
  done. Never set it in production.

### The setup pass (`api/setup_pass.rs`)

`POST /api/setup/pass` starts a one-time pass. It is idempotent and refuses
with 400 while AI is not connected. Meet yourself and `MeetReadyNotice` are
the only callers. The pass:

1. waits up to `SETTLE_LIMIT` for the last 7 days to stop arriving, because
   devices paired a moment ago are still sending them;
2. matches people across contacts, calendar and mail from 90 days back to 30
   ahead;
3. writes each of the last 7 finished days, oldest first, through the
   nightly chain. A day with too little in it gets no page, and a day that
   already has a page keeps it;
4. composes Meet yourself (`api/setup_meet.rs`): one Standard call for the
   two sentences, the first read and the quote, then one run of
   the `meet-yourself` skill when at least five days are written.

Rules:

- **Progress lives in rows** (`app_user_profile.setup_pass_started_at`, one
  `app_setup_pass_days` row per day), and
  every step can run twice without doing its work twice, so a pass stopped
  by a restart carries on at the next start.
- **The pass has a spend limit and a call limit** (`SPEND_LIMIT_MICROS`,
  `CALL_LIMIT`), and the skill run's own limit (`SKILL_RUN_MICROS`) must fit
  under it. The spend goes to the wallet like any other background call.
- **The findings (`api/findings.rs`) use no model.** Each compares two
  groups of the person's own nights and is shown only when the gap is clear.

---

## Network edge cases

| Situation | Behavior |
|---|---|
| **Client-isolated wifi** (offices, hotels) | The SSH session the install ran in is the transport. The handoff prints `ssh -L 8000:localhost:8000 user@server` and the address `http://localhost:8000` to give the app, with port 18000 as the fallback when 8000 is busy. A browser at the forwarded address arrives over loopback TCP, which an installed server treats like any unpaired device. A browser uses `ssh -L 8000:/run/virtues/console.sock` instead, which is the owner for a login in `virtues-console` (`console_socket.rs`). |
| **Nobody pairs within 90 seconds** | `virtues pair` (`wait_for_new_device`) prints a hint that the network may block device-to-device traffic: the forward recipe over SSH, otherwise a hotspot or a network the person controls. |
| **The app's search finds nothing** | The Server step falls back to address and code. Every handoff lists the raw LAN IP beside the mDNS name. |
| **Server set up in one place and moved** | Reachability is assessed wherever the server runs. Setup never depends on inbound reachability; remote access is the server dialing out to the relay. |
| **Two servers on one LAN** | mDNS adds a suffix, and the CLI prints the server's actual name. Before an owner, each server's number appears in the app's list. |

---

## CLI surface

Three human verbs:

| Verb | Question it answers |
|---|---|
| `virtues pair` (aliases `login`, `link`) | *Connect a device.* Prints the code, how long it lasts, the QR code and the addresses, then waits for a device (`--no-wait` exits at once). |
| `virtues status` | *How is it.* The server's state; `--json` for pasting into a support thread. |
| `virtues doctor` | *What is wrong.* It never binds the iroh endpoint and treats the database as optional, so it answers when other parts are broken. Every issue names a command that fixes it, and the exit code is 1 on an error. |

Everything else is plumbing or admin: `init` (hidden, run by the installer;
it is plumbing and never a wizard), `device`, `migrate`, `backup`,
`restore`, `volumes`, `update`, `prepare`, `activate`, `rollback`,
`channel`, `reindex`, `configure-inference`, `uninstall`. `subscribe` and
`account-login` are hidden, and `reset --keep-data` (hidden) revokes devices
so setup opens again. The operator runbook is [recovery.md](recovery.md).

**Wrong-user self-correction:** on an installed server, commands that touch
the database re-exec as the `virtues` service user, because Postgres uses
Unix-socket peer auth and the login user has no role. Permanent Postgres
auth errors fail fast with the `sudo -u virtues` hint.

---

## Paths ruled out

Do not rebuild one of these without first addressing why it failed.

- **Setup in a browser.** A browser can reach the server but cannot pair,
  because pairing stores an iroh key that a browser tab cannot keep. A
  browser flow leaves the person one step from the end.
- **A pairing link in the install output.** Same reason. The output points
  to the app download.
- **A codename for the server.** A two-word name ("Quaint Tern") meant
  nothing to testers. Before an owner the server goes by a number; after, by
  the owner's name.
- **Setup without a terminal** (Bluetooth provisioning, a setup hotspot, an
  on-server screen). It was built for the hardware Virtues no longer sells
  and removed with it. The reasoning is in
  [onboarding-paradigm.md](../archive/onboarding-paradigm.md).

---

## Open questions

The DIY plan's open decisions are the current list
([onboarding-diy-plan.md](../plan/onboarding-diy-plan.md#open-decisions)).
Also open:

1. **Windows and Linux on their own copy of the app.** Until then they pair
   on `connect.html` and keep its duplicate pairing code.
2. **Drop-off visibility versus privacy.** With no telemetry we never learn
   where setup loses people. Decide between nothing and an explicit opt-in
   at the end.
