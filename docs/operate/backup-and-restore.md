---
title: Backup and restore your server
description:
  How to back up a Virtues server to a drive, and restore it from an archive.
updated: 2026-12-08
reviewed: 2026-12-08
---

## Back up your Virtues server

You can back up your server on Linux or with your Mac. If you set up the backup
on Linux, it automatically backs up each night. If you want to back up on a Mac,
it requires a manual backup.

### Set up a back up for Linux

Virtues can automatically back up on a Linux. Your back up files output as
`.tar.gz.age`. After you complete this set up, your server runs the same
commandevery night at 4:00 AM in your profile's time zone, and skips drives that
aren't attached.

**Important**: It's critical to copy your recovery key to a second location
before you continue, otherwise its un-recoverable.

1. Mount your external disk to your server.
2. To register your drive, run:

   ```bash
   sudo virtues volumes add /path/to/mount --name "study drive"
   ```

3. Create the recovery key.

   ```bash
   sudo virtues backup --init-key
   ```

4. **Critical**: Copy and store your recovery key separate from your server for
   future reference.
5. Create your first backup.

   ```bash
   sudo virtues backup --volume all
   ```

---

<!--
1. **Register your drive.** Mount an external disk and run this once:

   ```bash
   sudo virtues volumes add /path/to/mount --name "study drive"
   ```

2. **Create the recovery key.** Run this once:

   ```bash
   sudo virtues backup --init-key
   ```

   The command prints your recovery key once and doesn't save it. Copy it
   somewhere safe before you press Enter. If you lose it, every archive you've
   made is unreadable, and nobody, not even Virtues, can recover it for you. In
   the app's Terminal, hold Shift while you drag to select it: a plain drag
   copies it to your server's clipboard, not your device's.

3. **Store the key.** Keep it somewhere separate from the server, in more than
   one copy: a password manager, a printout in a drawer, or a note in a safe.
   Keep it away from your archives: never on the backup drive, and never in the
   same note or folder.

4. **Make the first backup.** Run this:

   ```bash
   sudo virtues backup --volume all
   ```

   The command writes one encrypted archive to every attached drive, named with
   the time it was taken and ending in `.tar.gz.age`. From then on, your server
   does the same every night at 4:00 AM in your profile's time zone, and skips
   drives that aren't attached.

5. **Back up any time.** Run `sudo virtues backup`. It writes to
   `/var/lib/virtues/backups/` (`/usr/local/var/virtues/backups/` on a Mac). Add
   `--output <path>` to write somewhere else, or `--force` to overwrite an
   existing file.
-->

### On a Mac

Do steps 2 and 3, then run this whenever you want a backup:

```bash
sudo virtues backup --output /path/to/archive.tar.gz.age
```

## Restore

Restoring **replaces the server's current state** with the archive's: the
database, the lake, your skills and sites, and the environment file. Restore
deletes any file in the lake that isn't in the archive. You can't undo it or
preview it first.

1. **Get Virtues running.** On a new machine, install Virtues first and make
   sure its database is running.
2. **Stop the server.** Restore refuses to run while it's running, unless you
   add `--force`:

   ```bash
   sudo systemctl stop virtues                       # Linux
   sudo launchctl bootout system/com.virtues.server  # Mac
   ```

3. **Restore.** Run this:

   ```bash
   sudo virtues restore /path/to/archive.tar.gz.age --key-file /path/to/key
   ```

   To restore from a registered drive, pass its mount path, not its name or id:
   `sudo virtues restore --from-volume /path/to/mount --key-file /path/to/key`.
   If an increment is missing from the drive, restore continues without a
   warning, so check the drive's contents first. After it runs, it prints the
   commands that start the server and pair a device.

Restore checks the archive before it changes anything. It refuses an archive
from a newer version of Virtues than the one you run; if that happens,
[upgrade](/docs/operate/upgrading) first. Otherwise, restore gives you five
seconds to press Ctrl-C. After it has started replacing data, Ctrl-C leaves the
server partly restored, so run the restore again.

When restore finishes, it checks that the encryption key in `virtues.env` opens
the passwords and sign-ins it restored. If it doesn't, restore exits with an
error. Put the `virtues.env` from the server the backup came from in
`/var/lib/virtues/` (`/usr/local/var/virtues/` on a Mac), run
`sudo virtues migrate`, then start the service.

## Check an archive

To check that an archive decrypts and is intact, run this on any machine:

```bash
virtues backup --verify /path/to/archive.tar.gz.age --key-file /path/to/key
```

The command re-hashes every file against the manifest and writes nothing. It
also confirms that your saved recovery key works. Run it by hand from time to
time, and after `--rotate-key`, once on an archive made before and once on one
made after. Nothing verifies archives on a schedule.

---

## How drive backups work

Your server identifies a drive by its filesystem UUID (an ID the drive carries),
so it recognizes the drive wherever it's mounted. It reads and writes only
inside its own folder on the drive.

On a drive, your server saves a full snapshot of the database, environment file
and skills, and the lake in separate increments that hold only what's new. Your
server deletes old full snapshots only when the drive starts filling up, and
never the newest one. It never deletes increments. A backup refuses to start if
it would leave less than 1 GB free on the drive, or less than 2 GB on your
server's own disk.

## The recovery key

If you press Enter without saving the key, `sudo virtues backup --init-key`
refuses to run again and names the file to delete. Delete it and run the command
again. A new key can't open archives made with an old one, which is why the
command refuses while a key exists.

## Archive contents

An archive holds the database, with your server's network identity and its list
of paired devices, the environment file (`virtues.env`), the data lake of
recordings and uploads, your own skills and sites, and a manifest of checksums.
It doesn't hold the downloaded model files, the release channel or the recovery
key.

- **Protected only by your recovery key:** every password, sign-in and key your
  server has saved, and the key that unlocks them. Anyone with an archive and
  the recovery key can read all of them.
- **Not encrypted:** the `pre-update-*.dump` files in the backups folder, which
  each update makes (`pre-upgrade-*.dump` from older releases). Copy only the
  `.tar.gz.age` files.
- **Not encrypted:** what a backup drive shows: the archives' timestamps, your
  server's hostname as a folder name, and a small marker file holding the
  drive's UUID.

## A key from an earlier release

A key that starts `AGE-SECRET-KEY-1`, without `PQ`, is an older X25519 key. It
still works, and nothing replaces it for you. The public half is in
`/var/lib/virtues/backup-recipient` (`/usr/local/var/virtues/backup-recipient`
on a Mac): a post-quantum key's starts `age1pq1`. To move to a post-quantum key,
run this:

```bash
sudo virtues backup --rotate-key
```

The command shows a new recovery key in the same banner as `--init-key`.
Archives written from then on use the new key. Archives that already exist open
only with your **previous** key, so keep both. Keep both in one key file, one
per line. That file opens archives made with either key, and your server ignores
lines that start with `#`.

```
AGE-SECRET-KEY-PQ-1…
AGE-SECRET-KEY-1…
```

## How restore works

The disk needs room for the archive plus 2 GB, because restore extracts it into
your server's `staging` folder. A backup or restore that is cut off can leave an
unencrypted copy of your database there. The next one deletes it, or names the
folder for you to delete.

## Restore on new hardware

- **The recovery key isn't restored.** Run `sudo virtues backup --init-key` on
  the new machine before its first backup. Archives from the old server still
  need the old recovery key. Delete the key file you passed to `--key-file` from
  the server when you're done, or the server can read its own backups again.
- **Devices paired before the backup reach the restored server.** A device
  paired after the backup needs to pair again. Don't run the old and new servers
  at the same time.
- **Moving your server in the app is coming soon.** **Move your server**, in
  Settings → Server, is disabled for now.

## Limits

- **Backups can't go to a cloud or network destination.** If all your copies are
  in the same building as the server, a fire can destroy all of them.
- **Opening an archive without Virtues needs age 1.3 or newer** for a
  post-quantum key. In an empty folder, run
  `age -d -i <key file> <archive> | tar xz`.
- **Settings → Server → Backup is read-only.** It shows whether backups are
  current, stale or failing, and lists the commands, each with a **Copy**
  button.
