---
title: Install Virtues on Linux
description: Install your Virtues server on a Linux machine you leave on, with one command.
updated: 2026-12-08
reviewed: 2026-12-08
---



## Read the install script (optional)

The install command below runs the install script as root (the administrator
account). To read the script first without running it, run this command. The
script opens in a viewer in your terminal. **Press `q` to close it.**

```bash
curl -sSL https://virtues.com/sh | less
```

Or, for a plain summary of its five steps, see
[What the install script does](#what-the-install-script-does).

## Run the install command

For a prerelease, an exact version, storing your files on a separate disk from
the one Virtues runs on, or an unattended install, use one of the
[alternate ways to install](#alternate-ways-to-install) instead.

Run this command on the machine that will become your server:

```bash
curl -sSL https://virtues.com/sh | sudo sh
```

That installs the newest stable release. Before it installs anything, the
installer reports:

- **Your disk type.** If it's a microSD card or a network share, stop and
  move to an SSD. For what each type means, see
  [How Virtues uses storage](/docs/setup/requirements#how-virtues-uses-storage).
- **Ports already in use.** The installer checks ports `8000` and `18181`,
  for the server itself and the embedding server. If either is in use on a
  fresh install, stop the program using it before you continue. If you're
  reinstalling, expect this warning.

## Choose how search runs

The installer asks: **How should search run?**

- **On this computer's CPU (recommended):** search runs on this machine's
  processor, and the installer sets it up for you.
- **On an embedding server I run**: choose this to use an existing custom
  embedding server, a separate program you run on this machine's GPU or NPU,
  or on another computer on your network. The installer asks for its URL and
  tests it. If you haven't set one up yet, follow [Set up a custom embedding
  server](/docs/inference) first.

If the installer finds a GPU or NPU, it adds a note above these two answers,
linking to [GPU and NPU acceleration](/docs/setup/accelerators). Search and
your first index run much faster on an embedding server on that hardware, and
you can set one up now or later. To do it now, follow that guide, then choose
**On an embedding server I run**.

After you answer, the install takes about ten minutes. It ends by printing a
six-digit pairing code, your server's addresses and a QR code. Open the Virtues app and enter the code, or scan
the QR code with it.

The installer doesn't change four of your system's settings: automatic
updates, the firewall, the system locale and the machine's name. Instead, for
each one that isn't already set for a server, it prints the command to change
it yourself, such as `sudo hostnamectl set-hostname virtues` to name the
machine `virtues`. To have the installer change them for you, install with
[`--appliance`](#alternate-ways-to-install).

## Next steps

With the pairing code on screen, pair your first device:
follow the steps for your [Mac](/docs/setup/devices/mac) or [iPhone](/docs/setup/devices/iphone).

---

## Troubleshooting

If anything looks wrong during the install, run this first:

```bash
virtues doctor
```

It reports:

- How search is set up.
- Whether your embedding server is answering.
- Whether your server can be reached from outside your network.

Each finding includes the command to investigate it. For the other
commands, see [The CLI](/docs/operate/cli), or run `virtues --help`.

## Alternate ways to install

To install differently, run one of these instead of the recommended command:

- **A prerelease.** For what release channels are, see
  [Upgrading](/docs/operate/upgrading).

  ```bash
  curl -sSL https://virtues.com/sh-pre | sudo sh
  ```

- **An exact version.**

  ```bash
  curl -sSL https://virtues.com/sh | sudo VIRTUES_VERSION=vX.Y.Z sh
  ```

- **With your files on a different disk.** Point `DATA_DIR` at a disk inside
  your server, not a network share. Your files go there: attachments,
  recordings and documents. The database, which holds the text and details
  of every record, stays in `/var/lib/virtues-postgres`. `DATA_DIR` defaults
  to `/var/lib/virtues`.

  ```bash
  curl -sSL https://virtues.com/sh | sudo DATA_DIR=/path/to/disk sh
  ```

- **On a machine dedicated to Virtues.** `--appliance` also sets what
  a dedicated server needs. It turns on automatic security updates, which
  apply security fixes only, never feature updates, and never restart the
  server on their own. If the ufw firewall is on, it opens what your devices
  need to find and reach the server on your network: TCP port 8000, mDNS, and
  UDP port 51820. It names the machine `virtues`, so it answers at
  `virtues.local`. It sets the system locale to `C.UTF-8` when it isn't UTF-8
  already. Installing again without `--appliance` keeps these settings.

  ```bash
  curl -sSL https://virtues.com/sh | sudo sh -s -- --appliance
  ```

- **Unattended.** To answer **How should search run?** ahead of time, add
  `VIRTUES_INFERENCE=bundled` for **On this computer's CPU (recommended)**,
  or `VIRTUES_INFERENCE=manual VIRTUES_EMBED_URL=<URL>` for
  **On an embedding server I run**. For example:

  ```bash
  curl -sSL https://virtues.com/sh | sudo VIRTUES_INFERENCE=bundled sh
  ```

## What the install script does

When you run the install command, the install script does five things:

1. Checks that you're on Linux with an `x86_64` or `aarch64` processor, or on
   a Mac with Apple silicon, and running as root.
2. Finds the newest stable release.
3. Downloads the installer and its checksum file (`.sha256`).
4. Checks that the installer matches the checksum.
5. Runs the installer.

If the checksum file is missing or doesn't match, the install script stops without
running the installer. It doesn't fall back to trusting HTTPS alone, because
a missing checksum file means a packaging bug, and the installer runs as root.
