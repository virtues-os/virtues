---
title: iPhone
description: Pair an iPhone with your Virtues server, as your first device or from a computer you've already paired.
updated: 2026-12-08
reviewed: 2026-12-08
---

The Virtues iPhone app needs iOS 26.2 or later.

## Pair your iPhone as your first device

> Not yet tested on real hardware.

1. **Install the app and begin Setup.** Install the Virtues iPhone app from the
   App Store and open it. Choose **Begin Setup**.
2. **Connect to your server.** At **Scan your server's code**:
   - Choose **Open the camera** and point it at the QR code the installer
     printed.
   - If you can't scan it, choose **Find it on this network** or
     **Type the address and code**, enter the six-digit pairing code the
     installer printed, and choose **Connect**. Check that the fingerprint
     matches the one beside your code, which confirms it's your server, then
     choose **Continue**.
   - If the code didn't work, run `virtues pair` in a terminal on your server
     for a new one.
   - If you don't have a server yet, choose **I don't have a server yet**. Your
     iPhone can't be your server, which needs a computer that stays on. To set
     one up, see
     [Install Virtues on Linux](/docs/setup/install) or
     [Install Virtues on a Mac mini](/docs/setup/install-mac-mini).
3. **Set up your assistant.** At **Introduce yourself**, name your assistant,
   say what it should call you, and say where home is. At **Connect your AI**,
   choose **A Virtues subscription** or **Your own AI**. For your own AI, see
   [Bring your own AI](/docs/understand/byo-ai).
4. **Let Virtues collect from this iPhone.** At **Connect this iPhone**, choose
   **Turn on** for each thing you want to share: Location, Health, Microphone,
   Photos, Contacts and Calendar. Allow each one when iOS asks. Before the
   microphone turns on, confirm what it records.
5. **Pair your Mac.** At **Connect your Mac**, choose **Pair a Mac** to see the
   address and code to type into the Mac app.
6. **Import your AI chats.** Choose **Request export** for ChatGPT or Claude.
   When the export arrives by email, choose **Choose a file** and pick the
   zip. The ChatGPT export can take days.
7. **Add other connections.** Connect any other account you use.
8. **Meet yourself.** Read what your server has found so far, then choose **Open Virtues**.

To do steps 4 to 7 later, choose **Skip for now** at each. You can finish them
from Devices and Sources.

---

## Pair your iPhone from a paired computer

To pair your iPhone from a Mac you've already paired, open Devices in the
Virtues app on the Mac, choose **Add a device**, then **An iPhone**. Or, during
the Mac's Setup, use **Connect your phone**. Either way, the Mac shows two
codes: the first gets the app, and the second pairs it. On your iPhone, install
the app, choose **Begin Setup**, then **Open the camera**, and scan the second
code. From the Mac app, this works on any network.

Anyone who photographs the second code gets access to your server, so don't
show it on a shared screen. For more, see
[Reaching your server](/docs/operate/reach#pairing-a-device).

If you've already paired another device, and named your assistant and
connected your AI there, Setup is shorter on this iPhone: after you scan, it
starts at **Connect this iPhone**. When it ends, choose **Open Virtues**.
