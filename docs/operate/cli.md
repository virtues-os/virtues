---
title: The CLI
description: The virtues command - checking the server's health, pairing devices, moving between releases, and the maintenance verbs you'll actually use.
updated: 2026-12-08
---

Installing puts a `virtues` binary on the server. It's the same program that
serves the web app, and it's how you do anything that needs to happen on the
machine itself rather than through a paired device.

`virtues --help` lists every command. This page covers the ones you're
likely to use. The rest are used internally by the service or by people
working on Virtues itself.

## Seeing what's going on

```bash
virtues status
```

Server health in one screen: identity, subscription, and which devices are
paired. When something is wrong and you want to send someone the full
details, `virtues status --json` prints the same information in a stable
machine-readable format.

```bash
virtues doctor
```

Checks the server and ends with a list of problems, or says it's healthy. It
shows whether the search model is on disk and its embedding server is
answering, how devices reach the server (network, relay and paired devices),
and whether crash reports are on. On a Mac it also shows whether FileVault is
on. Each problem comes with the command that fixes it. It still runs when the
database is broken, and marks what it couldn't read as unknown.

## Devices

To connect a new device to your server, pair it:

```bash
virtues pair
```

It prints a code to type into the app, then waits. On a server that's already
yours, each code is new, works once, and expires after thirty minutes.
Running the command again creates a new code instead of reprinting the last
one, so use the code from the most recent run. (An unclaimed server, during
setup, shows a standing code instead. It changes every 15 minutes and is
replaced once a device uses it.) `login` and `link` still work as aliases.

The server keeps an allowlist of devices that can reach it, and that
allowlist is the only authentication:

```bash
virtues device ls          # who can reach this server
virtues device add         # print a pair code for a new one
virtues device rm <id>     # revoke one — its next connection is refused
```

## Sensitive actions

A few actions need the Virtues app itself on one of your paired devices:
showing a saved password or key, adding a device, choosing who receives your
AI requests (your own key or a ChatGPT sign-in), opening the server's
Terminal, and account and billing changes such as auto top-up or deleting the
account. The app signs each of these
requests with that device's own key, and your server refuses the request
without that signature. There is nothing to approve: the app signs as you
click. Requests made on the server itself, such as from its own screen, need
nothing extra.

## Releases

```bash
sudo virtues update        # move to the newest release on your channel
sudo virtues rollback      # flip back to the previous one
virtues channel            # print the channel this server follows
sudo virtues channel pre   # follow prereleases from now on
```

Setting the channel saves it. `--pre` applies to a single update only, so a
server meant to follow prereleases stops taking them the first time someone
runs a plain `virtues update`. It stays on its build until a stable release
is newer. Set the channel once instead.
[Updates](/docs/operate/upgrading) covers the whole model, including
pinning a version.

To split the work, doing the slow download now and installing later,
`sudo virtues prepare` stages and verifies a release without touching the
running server, and `sudo virtues activate` installs what it staged.

## Data

```bash
sudo virtues backup     # snapshot the server into one tarball
sudo virtues restore <tarball>     # replace this server's state from one
virtues volumes ls                 # registered backup destinations
sudo virtues export [folder]       # everything as readable files
```

Backups are encrypted to a recovery key you create once with
`sudo virtues backup --init-key`, and the server doesn't keep that key. Each
archive holds every saved password and key, and the key that opens them, so
anyone with an archive and your recovery key can read all of it. See
[Backup & restore](/docs/operate/backup-and-restore) before you rely on any of
this.

`virtues export` writes a copy you can read without Virtues: each kind of
record as JSON lines in `records/`, your pages as Markdown in `pages/`, and
your recordings, photos and documents in `files/`. Keys, passwords and
sign-ins are left out, and the copy isn't encrypted, so keep it somewhere only
you can read. Without a folder it writes a new folder under
`/var/lib/virtues/exports/` (`/usr/local/var/virtues/exports/` on a Mac). A
folder you name must be new or empty. `--skip-files` leaves out `files/`.

## Maintenance

```bash
virtues reindex
```

Rebuilds the derived search index from your source data with the current
model. It changes only the index, never your data, so it's safe to run when
the index is stale or doesn't match the model.

```bash
virtues configure-inference
virtues configure-inference --embed-url http://127.0.0.1:8080
sudo virtues configure-inference --recommended
```

With `--embed-url`, the command moves search to another embedding server,
such as llama.cpp on your GPU
([GPU and NPU acceleration](/docs/setup/accelerators)). It keeps your
index when the new server runs the same model, and re-embeds from source when
it doesn't. After that, you manage the model and updates don't change it.

With `--recommended`, it switches back: Virtues runs the model it recommends
on the server's CPU and keeps it current, and search keeps using your server
until the index is rebuilt for the new model. On a Mac, `--recommended` is
coming soon.

With no options, it re-checks the current server after you change models and
offers to re-embed. Run this form when the server reports a fingerprint or
dimension mismatch.

## Leaving

```bash
sudo virtues uninstall
```

Prints the exact manifest of everything it found before touching anything, and
asks you to type the server's hostname to confirm. A distro PostgreSQL server
and Avahi are left alone. The PostgreSQL that Virtues bundles, which new
installs use, is removed with its data. On Linux, if a firewall is on, it
closes the rules the installer opened for TCP 8000 and mDNS, and UDP 51820 if
an earlier installer opened it. A rule that was already open before the install
stays open. On a Mac, it removes
Virtues from the macOS firewall.
