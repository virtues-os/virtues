---
title: Updates
description: How a Virtues server moves between releases - automatic updates, channels, rollback, and recovery.
updated: 2026-12-09
reviewed: 2026-12-08
---

Before an update changes your database, your server saves a full copy of it,
and it won't update if it can't save that copy first.

## Automatic updates

In Settings → Server → **Updates**:

- **Install automatically** runs the nightly update. It's on by default.
- **Which updates** picks the channel: **Released** for tested releases, or
  **Beta** for prereleases, which can break.

The page also shows whether an update is available, with **Check again** and
**Download and install**.

## Update now

To update immediately, run this on the server:

```bash
sudo virtues update
```

The command used to be called `upgrade`, and that name still works. A server
on an older release only knows `upgrade`, so use that name for its next update.

## Other commands

| Command | What it does |
|---|---|
| `virtues update --check` | Reports the version you'd get, without updating. Add `--pre` for the prerelease line. |
| `sudo virtues channel pre` | Follows prereleases from now on. `sudo virtues channel stable` goes back. |
| `sudo virtues update --pre` | Installs the newest prerelease once, without changing the channel. |
| `sudo virtues update --version vX.Y.Z` | Installs a specific tag. A tag older than the one you run needs `--force`. |
| `sudo virtues rollback` | Returns to the previous release. Doesn't undo database changes; prints the newest pre-update database copy and the command that restores it. |

## If your install is too old

Very old installs predate the layout the updater expects. The command tells you
when yours does. Run the installer, which migrates in place:

```bash
curl -sSL https://virtues.com/sh | sudo sh
```

Running the installer again is safe for your data. It brings the Virtues
programs and the on-disk layout up to date, then restarts the server. It keeps
your database, your data lake of recordings and files, your encryption key, your
paired devices, and your update channel. It resets or wipes nothing.

## If an update refuses to downgrade

Release numbers started over in October 2026, so a server last updated before
then runs a version numbered higher than the newest release. `sudo virtues
upgrade` refuses to move it, and nightly updates stop. A release that old only
knows the command's old name, `upgrade`, so the commands in this section use it.

One forced update fixes it. Check your build with `virtues --version`. If it
shows `-staging.N`, you're on a prerelease:

```bash
sudo virtues upgrade --pre --force
```

Otherwise:

```bash
sudo virtues upgrade --force
```

The update runs as its own unit, so the restart can't stop it. The Terminal
disconnects for a minute or two; then run `virtues --version` again. If it
still shows the old version, check `sudo journalctl -u virtues-upgrade -n 50`
on Linux, or `/Library/Logs/Virtues/updater.log` on a Mac.

`--force` also skips the check that a release's database changes fit your
server.

---

## App updates

The Mac and iPhone apps update separately from your server.

- **The Mac app** updates itself. A few seconds after it opens, and every six
  hours after, it checks GitHub for a new version and installs it in the
  background. The new version takes effect the next time you open the app, or
  after the app has been hidden for a couple of hours. It follows the stable
  line even when your server is on Beta.
- **The Mac collector** reads this Mac's messages, apps and browsing. It ships
  inside the Mac app and updates with it: an app update replaces the collector
  and restarts it, so it has no separate update.
- **The iPhone app** updates through the App Store, like any other app.

## How updates work

The server program, web app and skills update together in one atomic switch: a
failure before the switch changes nothing, and after it your server returns to
the previous version on its own.

Your database is separate. Before migrating it, your server saves an unencrypted
copy as `pre-update-<old>-<new>.dump` in `/var/lib/virtues/backups/`
(`/usr/local/var/virtues/backups/` on a Mac), keeps the last two, and refuses to
update if it can't write that copy. Copies made by older releases are named
`pre-upgrade-<old>-<new>.dump`. Migrations only move forward, so `virtues
rollback` restores the program but not the database; if a migration goes wrong,
you restore that copy by hand. A failed update and `virtues rollback` both print
the steps. Restoring the copy loses anything written after the update started.

Each update restarts your server, so your devices drop for a minute or two and
reconnect on their own.

The nightly update runs at a random time in the half hour after 3:00 in your
home timezone. If a release fails to install, your server waits for a newer one.

Your server remembers its channel, so a plain `sudo virtues update` follows
whichever line it's on. The channels are **Stable** (`vX.Y.Z`, **Released** in
the app) and **Prerelease** (`vX.Y.Z-staging.N`, **Beta**). Switching from Beta
back to Released doesn't downgrade your server; it stays on its build until a
stable release catches up.
