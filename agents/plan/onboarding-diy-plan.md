# Onboarding for a server you install yourself

Status: slices 1 to 5 and 7 are built, and slice 6 is built for a Mac in
[macos-server-plan.md](macos-server-plan.md). Left: `connect.html` still
pairs Windows and Linux (slice 3), one open decision, and a walk of the whole
path on real devices, which this plan has no record of. What is built is
described in [build/onboarding.md](../build/onboarding.md). This plan
superseded the hardware parts of `setup-plan.md` (removed 2026-12-01, in git
history).

## What the owner decided

- **2026-11-15:** Virtues sells no hardware. Setup is for a person who
  installs the server from a terminal on a machine that stays on, then
  connects a Mac or iPhone app to it.
- **2026-11-15:** chapters and the interview are not part of setup.
- **2026-11-15:** "Delete hardware path". No hiding it behind appliance mode.
  Widened the same day to the display panel and Settings › Network's Wi-Fi.
- **2026-11-16:** Welcome stays, and the letter leaves Setup. The owner
  approved the revised flow on the onboarding canvas ("Yes, build it").
  Changed 2026-11-29: Setup no longer links the letter; it waits in Pages.
- **2026-11-23:** the Mac app may install the server ("This Mac, for now").
  The server stays its own program, and the app never starts or stops it
  otherwise.
- **2026-11-25:** "rm dragon entirely". The NPU engine and the chat's Local
  mode are gone, and every server runs search on its CPU.

## The flow as built

1. **Install, in the server's terminal.** `curl -sSL https://virtues.com/sh | sudo sh`.
   The end of the install prints the pairing code, how long it lasts, the
   server's addresses, and a QR code for the iPhone.
2. **Setup in the app,** in the order `orderFor` gives in
   `apps/web/src/lib/components/setup/setup.svelte.ts`: Welcome, Server, You,
   Your AI, this device and the other one, Chats, Connections, Meet yourself.
   A device that joins a server that is already set up opens its own step.

## Slices

1. **Install output and pairing.** Built: `print_link_output`
   (`virtues-core/src/main.rs`) prints the code's real lifetime, derived from
   `STANDING_ROTATE_INTERVAL_MIN` and `STANDING_GRACE_MIN` in `api/pair.rs`.
   Rejected: a server-wide limit on failed pair attempts, because it lets an
   attacker lock the owner out (the comment on `random_pair_code` says so).
2. **Setup order and steps.** Built. The server's `STEP_IDS`
   (`api/getting_started.rs`) still lists `timeline` and `interview`, so
   older apps read every step they know.
3. **The Mac stops using `connect.html`.** Built: the server step pairs by
   address and code (`prePair.pairByAddress`, `pairing.ts`). Left:
   `connect.html` still pairs Windows and Linux, which show the server's copy
   of the app, and keeps its own copy of the pasted-line split and the error
   mapping (dated TODOs in `pairing.ts` and `prepair.svelte.ts`).
4. **The iPhone scans the server's QR.** Built: `virtues pair` prints a
   terminal QR code of the same "address   code" line it prints for pasting,
   never a key (`qr_pair_line` in `cli/link.rs`, `print_qr_block`). The
   phone's scanner (`acceptScanned` in `connect.html`) reads it with
   `Router.splitPasted`. There is no `virtues://pair` link: `virtues://` is
   the scheme the app serves its own UI on. Pairing from another network is
   [relay-pairing-plan.md](relay-pairing-plan.md).
5. **Manual and agent docs.** Built: no hardware line was found in `docs/`,
   and the hardware-era documents were archived on 2026-11-16.
6. **Servers on a Mac or Windows machine.** The Mac is built
   ([macos-server-plan.md](macos-server-plan.md)). Windows is later.
7. **Delete the hardware setup path.** Built: the Bluetooth, four-word,
   Wi-Fi and owner screens are out of `connect.html`; the `improv_*`
   commands, `crates/virtues-improv`, `maintenance/ble_provision.rs`,
   `api/setup_phrase.rs` and the installer's appliance profile are gone;
   migration 0076 drops `app_setup_phrase` and `app_display`. Kept: the code
   that reads a Postgres cluster relocated to a data disk on upgrade, because
   servers installed on the old hardware have one.

`--appliance` now means only the operating system's policy for a dedicated
machine: automatic security updates, firewall rules, the hostname and the
system locale. Without it the installer prints each as advice.

## Open decisions

1. **Renaming the machine to `virtues`.** Changed in the code on 2026-11-29:
   the installer renames the machine only with `--appliance`
   (`configure_hostname`), and otherwise prints the command. `virtues.local`
   depends on the rename. This plan has no owner decision on it.
2. **Where chapters live** now that the interview is out of setup.
