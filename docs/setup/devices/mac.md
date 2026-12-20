---
title: Mac
description: Pair a Mac with your Virtues server, as your first device or a later one.
updated: 2026-12-13
reviewed: 2026-12-08
---

The Virtues desktop app needs macOS 26.2 or later.

Note: to pair, your Mac needs to be on the same network as your server, such
as your home Wi-Fi. After pairing, your Mac can reach your server from
anywhere.

## Pair your Mac as your first device

> Not yet tested on real hardware.

1. **Install the app.** Download the Virtues desktop app from
   [virtues.com/downloads](https://virtues.com/downloads), drag it to
   Applications, and open it. At **How do you want to start?**, choose
   **Connect to my server** if your server is installed, or
   **Install Virtues** if it isn't.
2. **Install your server, if you haven't.** After **Install Virtues**, pick
   what brings you here if you like, then choose **Begin Setup**. At
   **Where should Virtues run?**, choose **A separate server**, then
   **Continue**. Run the command it shows on your server, then choose
   **Find my server**. To install the server, see
   [Install Virtues on Linux](/docs/setup/install) or
   [Install Virtues on a Mac mini](/docs/setup/install-mac-mini). To run the
   server on this Mac instead, choose **This Mac, for now**, and see
   [Install Virtues on a MacBook](/docs/setup/install-macbook).
3. **Connect to your server.** At **Find your server**:
   - Choose your server, then **Continue**. If it isn't listed, choose
     **Enter an address instead**.
   - At **Enter your code**, enter the six-digit pairing code the installer
     printed, and choose **Connect**.
   - Check that the letters match the ones beside your code, which confirms
     it's your server, then choose **They match**. Setup goes on by itself.
   - If the code didn't work, run `virtues pair` in a terminal on your server
     for a new one.
4. **Choose how Virtues looks.** At **How should Virtues look?**, pick the
   appearance, the background and the layout, then choose **Continue**. You
   can change all of it later in Settings.
5. **Connect your AI.** At **How should Ada think?**, choose
   **A Virtues subscription** or **Your own AI**. For your own AI, see
   [Bring your own AI](/docs/understand/byo-ai).
6. **Let Virtues collect from this Mac.** At **Add this Mac**, choose
   **Collect from this Mac**, then **Open Full Disk Access**. Drag
   `virtues-collector` into the list that opens in System Settings, and enter
   your Touch ID or password when asked. Your Mac then sends your messages,
   the apps you use and the sites you visit to your server.
7. **Pair your iPhone.** At **Add your phone**, scan the first code with your
   iPhone's camera to get the app, then choose **I have the app**. For the
   steps, see
   [Pair your iPhone from a paired computer](/docs/setup/devices/iphone#pair-your-iphone-from-a-paired-computer).
8. **Add your accounts.** At **Add your accounts**, choose **Connect** beside
   each account you use, then **Continue**.
9. **Import your AI chats.** At **Import your AI chats**, choose
   **Request export** for ChatGPT or Claude. When the export arrives by email,
   sometimes days later, choose or drop the zip on the page.
10. **Meet Ada.** Name your assistant, say what it should call you, and say
    where home is. Virtues fills in what it can from the mail you send and
    your phone's places, so check each one. Then choose **Read my week**.
11. **Meet yourself.** Your server reads your last week and writes each day
    down. When it's done, Virtues opens on the page for what brought you
    here. To go in sooner, choose **Open Virtues now**: your server keeps
    reading, and Virtues tells you when your week is ready. If your server
    hasn't received enough yet, choose **Skip for now**, and Virtues tells
    you when it's ready.

Steps 6 to 9 can wait. Choose **Skip for now**, or **Continue** with nothing
added, and finish them later from Devices and Sources.

---

## Pair your Mac as a later device

Your server accepts only devices you've paired with it, and each pairing
needs a six-digit code. To get one, open Devices in the Virtues app on a device that's already
paired, and choose **Add a device**, then **A computer**. Or, in a terminal on
your server, run `virtues pair`. Then install the app and pair as in steps 1
to 3 above, entering that code.

If you've already paired another device and connected your AI there, Setup
is shorter on this Mac: after you pair, it starts at **Add this Mac**. When
it ends, choose **Open Virtues**. If your other device is still choosing its
AI, this Mac waits at **Setup is open on another device** until it's done.

---

## If texts stop arriving from your Mac

Your Mac's collector checks every few minutes whether macOS still lets it
read Messages and Safari history. If it can't, your Inbox shows "Texts
stopped arriving from your Mac" with the day of your last text, and the
Virtues app sends you one notification.

To fix it, open System Settings, then Privacy & Security, then
Full Disk Access, and turn on `virtues-collector`. If it already looks on,
select it, remove it with the minus button, and add it again. Texts and
Safari history from the gap arrive on their own once it's on.
