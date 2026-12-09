---
title: Prerequisites
description: What you need before installing Virtues on Linux - a server that meets the system requirements, terminal and root access, curl, an internet connection, and a device to connect with.
updated: 2026-12-08
reviewed: 2026-12-08
---

> **Installing your server on a Mac?** To use a Mac mini as an always-on
> server, follow [Install Virtues on a Mac mini](/docs/setup/install-mac-mini).
> (An iMac or Mac Studio works the same way.) To try Virtues on a MacBook,
> follow [Install Virtues on a MacBook](/docs/setup/install-macbook).

Before you install, run each check below on the Linux machine that will
become your server. If every check passes, you're ready to install.

## Check your server

- **Terminal access to your server.** Connect a keyboard and monitor to it, or
  connect from another computer with `ssh you@your-server.local`. If you've
  never used SSH, use a keyboard and monitor for the install. To paste in
  most Linux terminals, press Ctrl+Shift+V, not Cmd+V or Ctrl+V.
- **Root access.** Run `sudo -v`. If it asks for your password and returns
  without an error, you have root access.
- **curl, the download tool.** Run `curl --version`. If it doesn't print a
  version, install curl with `sudo apt update && sudo apt install curl`.
  `apt update` refreshes Ubuntu's list of available software. On a fresh
  machine that list can be out of date, which makes the download fail.
- **An internet connection.** Run `curl -sI https://github.com`. If it prints
  lines starting with `HTTP`, your server is online. You don't need to open
  any ports on your router.
- **A server that meets the [System requirements](/docs/setup/requirements).**
  To check your RAM, disk space, processor and operating system, run the
  commands under
  [How to check each requirement](/docs/setup/requirements#on-linux).

## Get the Virtues app

You pair your server with the Virtues app on a Mac or an iPhone.
Download the desktop app from
[virtues.com/downloads](https://virtues.com/downloads), or the iPhone app
from the App Store. A web browser on another machine can't connect.
