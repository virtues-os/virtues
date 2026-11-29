---
title: Install script
description: Install Virtues on your own Linux machine with one command.
updated: 2026-11-15
---

## Read the install script (optional)

The install command further below runs the install script as root, with full control
of your machine. To instead read the script without running it, run this. The
script opens in a viewer in your terminal; **press `q` to close it**.

```bash
curl -sSL https://virtues.com/sh | less
```

[What the install script does](#what-the-install-script-does) explains each
step.

## Run the install command

Note: this is the recommended way to install. For a prerelease, an exact
version, your data on a different disk, or an unattended install, use one of
the [alternate ways to install](#alternate-ways-to-install) below instead.

Run this command on the machine that will become your server:

```bash
curl -sSL https://virtues.com/sh | sudo sh
```

That installs the newest stable release. Before it installs anything, the
installer reports:

- **Your disk type.** If it's a microSD card or a network share, stop and use
  a better disk. [System requirements](/docs/setup/requirements) explains
  each type.
- **Ports already in use.** The installer checks ports `5432`, `8000` and
  `18181`, for PostgreSQL, the server itself and the embedding server. On a
  fresh install, stop the program using that port before you continue. If
  you're reinstalling, this warning is expected.

## Choose how search runs

The installer asks: **How should search run?** Either way, search is designed
to run on your own local hardware.

- **On this computer's CPU** (recommended) is the standard setup: search runs
  on the CPU of the Linux machine you're installing Virtues on, and the
  installer sets it up for you.
- **On my own server**: choose this to use an existing custom embedding
  server, a separate program you run on this machine's GPU or NPU, or on
  another computer on your network. The installer asks for its URL and tests
  it. If you haven't set one
  up yet, follow [Set up a custom embedding server](/docs/inference) first.

If the installer finds a GPU or NPU, it prints a link to
[GPU and NPU acceleration](/docs/setup/accelerators) and asks the same
question with three answers instead:

- **On this computer's CPU for now** runs search on the CPU, as above. You
  can move it to the GPU or NPU any time after installing.
- **On a server I've already set up** is the same as **On my own server**.
- **Stop, so I can set up the server first** exits without installing
  anything. Follow the guide, then run the install command again.

After you answer, the installer finishes the install, which takes about ten
minutes, and ends by printing a six-digit pairing code, your server's
addresses, and a QR code. Open the Virtues app and enter the code, or scan
the QR code with it.

The installer leaves your system's own settings as they are: automatic
updates, the firewall and the system locale. For each one that a dedicated
server needs, it prints a line saying how to set it. To have the installer
set them, install with `--appliance`, as described below.

## Next steps

With the pairing code on screen, pair your first device:
follow [Connecting your devices](/docs/setup/devices).

---

## Troubleshooting

If anything looks wrong during the install, run this first:

```bash
virtues doctor
```

It reports:

- How search is set up.
- Whether your embedding server is actually answering.
- Whether your server can be reached from outside your network.

Each finding includes the command to investigate it.
[The CLI](/docs/operate/cli) covers the other commands, and `virtues --help`
lists all of them.

## Alternate ways to install

To install differently, run one of these instead of the recommended command:

- **A prerelease.** [Upgrading](/docs/operate/upgrading) explains release
  channels.

  ```bash
  curl -sSL https://virtues.com/sh-pre | sudo sh
  ```

- **An exact version.**

  ```bash
  curl -sSL https://virtues.com/sh | sudo VIRTUES_VERSION=vX.Y.Z sh
  ```

- **With your data on a different disk.** Point `DATA_DIR` at a disk inside
  your server, not a network share. It defaults to `/var/lib/virtues`.

  ```bash
  curl -sSL https://virtues.com/sh | sudo DATA_DIR=/path/to/disk sh
  ```

- **On a machine that is only your server.** `--appliance` also sets what
  a dedicated server needs. On Ubuntu and Debian it turns on automatic
  security updates, which apply security fixes only, never feature updates,
  and never restart the server on their own. If a firewall is on (firewalld,
  as on Fedora Server and RHEL, or ufw), it opens what your devices need to
  find and reach the server on your network: TCP port 8000, mDNS, and UDP
  port 51820. It sets the system locale to `C.UTF-8` when it isn't UTF-8
  already. Installing again without `--appliance` keeps these settings.

  ```bash
  curl -sSL https://virtues.com/sh | sudo sh -s -- --appliance
  ```

- **Unattended, without answering "How should search run?"** Add
  `VIRTUES_INFERENCE=bundled` to choose **On this computer's CPU**, or
  `VIRTUES_INFERENCE=manual VIRTUES_EMBED_URL=<URL>` to choose
  **On my own server**. For example:

  ```bash
  curl -sSL https://virtues.com/sh | sudo VIRTUES_INFERENCE=bundled sh
  ```

## What the install script does

When you run the install command, the install script does five things:

1. Checks that you're on Linux, on a supported processor (`x86_64` or
   `aarch64`), and running as root.
2. Finds the newest stable release.
3. Downloads the installer and its checksum file (`.sha256`).
4. Checks that the installer matches the checksum.
5. Runs the installer.

If the checksum file is missing or doesn't match, the install script stops without
running the installer. It doesn't fall back to trusting HTTPS alone, because
a missing checksum file means a packaging bug, and the installer runs as root.
