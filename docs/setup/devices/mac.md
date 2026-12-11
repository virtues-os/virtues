---
title: Mac
description: Pair a Mac with your Virtues server, as your first device or a later one.
updated: 2026-12-08
reviewed: 2026-12-08
---

The Virtues desktop app needs macOS 26.2 or later.

Note: to pair, your Mac needs to be on the same network as your server, such
as your home Wi-Fi. After pairing, your Mac can reach your server from
anywhere.

## Pair your Mac as your first device

> Not yet tested on real hardware.

1. **Install the app and begin Setup.** Download the Virtues desktop app from
   [virtues.com/downloads](https://virtues.com/downloads), drag it to
   Applications, and open it. Choose **Begin Setup**.
2. **Choose where your server runs.** At **Where Virtues runs**, choose
   **A separate server**, then **Continue**. Run the command it shows on your
   server, then choose **Find my server**. To install the server, see
   [Install Virtues on Linux](/docs/setup/install) or
   [Install Virtues on a Mac mini](/docs/setup/install-mac-mini). To run the
   server on this Mac instead, choose **This Mac, for now**, and see
   [Install Virtues on a MacBook](/docs/setup/install-macbook).
3. **Connect to your server.** At **Find your server**:
   - Choose your server, enter the six-digit pairing code the installer
     printed, and choose **Connect**. If it isn't listed, choose
     **Enter address and code**.
   - Check that the fingerprint matches the one beside your code, which
     confirms it's your server, then choose **Continue**.
   - If the code didn't work, run `virtues pair` in a terminal on your server
     for a new one.
4. **Set up your assistant.** At **Introduce yourself**, name your assistant,
   say what it should call you, and say where home is. At **Connect your AI**,
   choose **A Virtues subscription** or **Your own AI**. For your own AI, see
   [Bring your own AI](/docs/understand/byo-ai).
5. **Let Virtues collect from this Mac.** At **Connect this Mac**, choose
   **Collect from this Mac**, then **Open Full Disk Access**. Drag
   `virtues-collector` into the list that opens in System Settings, and enter
   your Touch ID or password when asked. Your Mac then sends your messages,
   the apps you use and the sites you visit to your server.
6. **Pair your iPhone.** At **Connect your phone**, scan the QR code with the
   iPhone app. For the steps, see
   [Pair your iPhone from a paired computer](/docs/setup/devices/iphone#pair-your-iphone-from-a-paired-computer).
7. **Import your AI chats.** Choose **Request export** for ChatGPT or Claude.
   When the export arrives by email, sometimes days later, drop the zip on the
   page.
8. **Add other connections.** Connect any other account you use.
9. **Meet yourself.** Read what your server has found so far, then choose **Open Virtues**.

To do steps 5 to 8 later, choose **Skip for now** at each. You can finish them
from Devices and Sources.

---

## Pair your Mac as a later device

Your server accepts only devices you've paired with it, and each pairing
needs a six-digit code. To get one, open Devices in the Virtues app on a device that's already
paired, and choose **Add a device**, then **A computer**. Or, in a terminal on
your server, run `virtues pair`. Then install the app and pair as in steps 1
to 3 above, entering that code.

If you've already paired another device, and named your assistant and
connected your AI there, Setup is shorter on this Mac: after you pair, it
starts at **Connect this Mac**. When it ends, choose **Open Virtues**.
