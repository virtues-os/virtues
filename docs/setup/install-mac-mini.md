---
title: Install Virtues on a Mac Mini
description:
  Install your Virtues server on a Mac  Mini, or any Mac with Apple silicon you
  leave on, such as a Mac Studio or an iMac.
updated: 2026-12-08
reviewed: 2026-12-08
---

## Install requirements

Your Mac needs Apple silicon (M1 or later) and macOS 26.2 or later. To check
each one, follow
[How to check each requirement](/docs/setup/requirements#on-a-mac).

## Run the install command

On the Mac mini, open Terminal and run:

```bash
curl -sSL https://virtues.com/sh | sudo sh
```

Enter your Mac's password when asked. The installer asks **How should search
run?** and ends by printing a six-digit pairing code, your server's addresses
and a QR code. For what each answer means, see
[Choose how search runs](/docs/setup/install#choose-how-search-runs).

## Next steps

With the pairing code on screen, pair your first device: follow the steps for
your [Mac](/docs/setup/devices/mac) or [iPhone](/docs/setup/devices/iphone).

---

## Your Mac as a server

Note: if FileVault is on and the power goes out, your server stays off when the
Mac starts up again, until someone logs in. The installer and `virtues doctor`
both tell you whether FileVault is on.

Virtues keeps your data in two places. The database, in
`/usr/local/var/virtues-postgres`, holds your records, chats, pages, projects
and tasks. The file store, in `/usr/local/var/virtues`, holds your recordings,
photos and documents.
