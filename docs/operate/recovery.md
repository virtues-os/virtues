---
title: When something breaks
description: Diagnosing a Virtues server that won't start, won't answer, or is behaving strangely - services, logs, health commands, and where everything lives.
updated: 2026-12-08
---

Start here when the server isn't working properly. This guide is on the web
so you can read it when the server itself is down.

Almost everything below needs a terminal on the server, over SSH or at the
keyboard.

## Is it running?

```bash
sudo systemctl status virtues
```

The server runs as a systemd unit called `virtues`, restarts itself on
failure, and waits for PostgreSQL before starting. If it's in a restart loop,
the reason is in the log:

```bash
sudo journalctl -u virtues -n 100 --no-pager
```

On Linux, everything logs to the journal. There is no Virtues log file to hunt
for.

A restart often fixes the problem:

```bash
sudo systemctl restart virtues
```

On a Mac, the server is the LaunchDaemon `com.virtues.server`. launchd
restarts it when it stops, and its wrapper waits for PostgreSQL before
starting it. It writes its log to a file, since a Mac has no journal:

```bash
sudo launchctl print system/com.virtues.server         # is it running?
sudo tail -n 100 /usr/local/var/virtues/logs/server.log # the log
sudo launchctl kickstart -k system/com.virtues.server  # restart
```

## What the server thinks of itself

```bash
virtues status
```

This shows identity, subscription and paired devices on one screen. To send
someone the full details, `virtues status --json` prints the same information
in a stable format that's easy to paste.

```bash
virtues doctor
```

Checks the server and ends with a list of problems, or says it's healthy. It
shows whether the search model is on disk and its embedding server is
answering, how devices reach the server (network, relay and paired devices),
and whether crash reports are on. On a Mac it also shows whether FileVault is
on. Each problem comes with the command that fixes it. It still runs when the
database is broken, and marks what it couldn't read as unknown.

These commands read the database, which belongs to the `virtues` service
user (`_virtues` on a Mac). You can run them as yourself: they restart as the
right user and print a line to say so.

## When the server crashes

If the server exits abnormally, it sends us the exit status and, for up to 50
recent error lines in its log, where each one failed: the code file and line,
and a panic's backtrace. The text of those lines stays on your server. This
lets us fix the crash without you having to report it. On a Mac, the server
sends the report when it next starts.

Your server also contacts Virtues and other services on a schedule: for
example, to get the weather, map files, updates and the list of AI models,
to check your subscription, and to sync the sources you've connected.

To turn the crash report off, set it in the server's configuration and restart:

```bash
sudo sh -c 'echo VIRTUES_DIAG=off >> /var/lib/virtues/virtues.env'
sudo systemctl restart virtues
```

Either way, the full log stays in the journal on your machine:

```bash
sudo journalctl -u virtues -n 200 --no-pager
```

On a Mac, the file is `/usr/local/var/virtues/virtues.env`, the restart is
`sudo launchctl kickstart -k system/com.virtues.server`, and the full log
stays in `/usr/local/var/virtues/logs/server.log`.

## The pieces

Besides the main service, a server runs an inference sidecar and, on new
installs, its own PostgreSQL:

| Linux unit | Mac LaunchDaemon | What it is |
|---|---|---|
| `virtues` | `com.virtues.server` | the server itself, on port 8000 |
| `virtues-embed` | `com.virtues.embed` | embedding model, on local port 18181 |
| `virtues-embed-next` | - | only while search moves to a new model, on local port 18183 |
| `virtues-postgres` | `com.virtues.postgres` | the database (older Linux installs use the distro's `postgresql`) |
| - | `com.virtues.updater` | runs updates as root when the server asks |

If search returns nothing or feels broken while the server is otherwise healthy,
suspect a sidecar:

```bash
systemctl status virtues-embed
journalctl -u virtues-embed -n 50
```

On a Mac:

```bash
sudo launchctl print system/com.virtues.embed
sudo tail -n 50 /usr/local/var/virtues/logs/embed.log
```

## Where things live

| What | Linux | Mac |
|---|---|---|
| Everything the server owns | `/var/lib/virtues` | `/usr/local/var/virtues` |
| Configuration and secrets | `/var/lib/virtues/virtues.env` | `/usr/local/var/virtues/virtues.env` |
| Your files and recordings | `/var/lib/virtues/lake` | `/usr/local/var/virtues/lake` |
| Models | `/var/lib/virtues/models` | `/usr/local/var/virtues/models` |
| Backups | `/var/lib/virtues/backups` | `/usr/local/var/virtues/backups` |
| Release channel | `/var/lib/virtues/channel` | `/usr/local/var/virtues/channel` |
| Logs | the journal | `/usr/local/var/virtues/logs` |
| Database (new installs) | `/var/lib/virtues-postgres` | `/usr/local/var/virtues-postgres` |
| The binary | `/usr/local/bin/virtues` | `/usr/local/bin/virtues` |

The backups folder also holds the unencrypted database copies an update
saves (see [How updates work](/docs/operate/upgrading#how-updates-work)).

The binary is a symlink into the currently active release, which is what lets
an update swap versions atomically and roll back with one flip.

## An update went wrong

A failure before an update switches releases leaves the server unchanged,
and a failure after the switch rolls straight back. If the release you're on
isn't working properly:

```bash
sudo virtues rollback
```

That returns the binary, the web app, and the actions runtime together. The
database is not rolled back - migrations only move forward, and the previous
release tolerates a newer schema. [Updates](/docs/operate/upgrading) has the
full model.

## You can't reach the server

If the server is healthy but your phone or laptop can't reach it, see
[Reaching your server](/docs/operate/reach). In short: check that
the device is still on the allowlist with `virtues device ls`, and re-pair
with `virtues pair` if it isn't.

## Search results are wrong or empty

If the server reports a model fingerprint or dimension mismatch - usually after
changing models - the index was built by a different model than the one now
answering:

```bash
virtues configure-inference
```

To rebuild the index from your source data:

```bash
virtues reindex
```

Neither command changes your data. The index is derived from it, so
rebuilding is always safe, just slow.

## Starting over

`virtues restore` replaces the server's state from a backup. It overwrites
your current data and there's no dry run, so read
[Backup & restore](/docs/operate/backup-and-restore) before you use it,
especially the part about the recovery key, which is shown only once.

To remove Virtues from the machine entirely, `sudo virtues uninstall` prints
everything it found before touching any of it and asks you to type the server's
hostname to confirm.
