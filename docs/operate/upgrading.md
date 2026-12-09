---
title: Updating
description: How a Virtues server moves between releases - channels, the atomic update, dry runs, and rollback.
updated: 2026-12-09
---

Updates are one command, run on the server:

```bash
sudo virtues update
```

It needs root, because the update replaces the installed binary and restarts
the service. It downloads and stages the whole new release before changing
anything, then activates it in one atomic switch. The binary, the web app and
the actions runtime are updated together, so the UI can't end up newer than
the server. A failure before the flip leaves the server exactly as it was; a failure
after the flip rolls straight back.

The command used to be called `upgrade`, and that name still works. A server
on an older release only knows `upgrade`, so use that name for its next
update.

## Channels

There are two release channels:

- **Stable** - `vX.Y.Z` releases. Use this unless you have a reason not to.
  It's the default for every command below.
- **Prerelease** - the newest staging build, versioned like
  `vX.Y.Z-staging.N`. You opt in with `--pre`. It's sometimes called *edge*
  or *nightly*.

Your server remembers its channel, so a plain `sudo virtues update` keeps
following whichever line it's on. `--pre` applies to one update only and
doesn't change the saved channel.

## Checking for an update

```bash
sudo virtues update --check
```

reports what's available without changing anything. Add `--pre` to check the
prerelease line. This is the dry run: it shows the version you'd get and
whether the server is ready to install it.

## Pinning a version

```bash
sudo virtues update --version v0.1.4
```

installs a specific tag instead of the newest release. `--version` takes
priority over `--pre`, which takes priority over the saved channel, which
defaults to stable.

## Rolling back

```bash
sudo virtues rollback
```

switches back to the previous release and restarts the service. The
database isn't changed. The server keeps releases
in slots on disk so the previous working release is still available.

## If the update says your install is too old

Very old installs predate the slot layout the updater expects. The command
will tell you, and the fix is the installer, which migrates in place:

```bash
curl -sSL https://virtues.com/sh | sudo sh
```

## If the update refuses to downgrade

Release numbers started over in October 2026. A server last updated before
then runs a version numbered higher than the newest release, so
`sudo virtues upgrade` refuses to move it. Your server won't fetch an update on
its own either, for the same reason. A release that old only knows the
command's old name, `upgrade`, so the commands in this section use it.

One forced update moves it onto the current line. In the app, open Terminal
under Developer and paste this line:

```bash
sudo systemd-run --unit virtues-upgrade --collect /usr/local/bin/virtues upgrade $(virtues --version | grep -qE "^virtues v[0-9.]+ " || echo --pre) --force
```

A server running a prerelease build, versioned like `vX.Y.Z-staging.N`, moves
to the newest prerelease. Its database can be ahead of the newest stable
release. Any other server moves to the newest release on its channel.

The update restarts the server, and the Terminal runs inside the server. So
the line starts the update in its own system unit, where the restart can't
stop it. Expect the Terminal to disconnect a minute or two later and reconnect
when the server is back. Then check the version:

```bash
virtues --version
```

If it still shows the old version, this shows what went wrong:

```bash
sudo journalctl -u virtues-upgrade -n 50
```

Over SSH you can run the update directly and watch it. On a prerelease build:

```bash
sudo virtues upgrade --pre --force
```

On anything else:

```bash
sudo virtues upgrade --force
```

Like any update, it saves a copy of your database before anything changes and
keeps the release you had, so you can roll back. After the move, regular
updates work again.

Keep `--force` for this move. It also skips the check that a release's database
changes fit your server.
