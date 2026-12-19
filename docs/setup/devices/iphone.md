---
title: iPhone
description: Pair an iPhone with your Virtues server, as your first device or from a computer you've already paired.
updated: 2026-12-13
reviewed: 2026-12-08
---

The Virtues iPhone app needs iOS 26.2 or later.

## Pair your iPhone as your first device

> Not yet tested on real hardware.

1. **Install the app.** Install the Virtues iPhone app from the App Store and
   open it. It opens on **Scan your server's code**.
2. **Connect to your server.** At **Scan your server's code**:
   - Choose **Open the camera** and point it at the QR code the installer
     printed.
   - If you can't scan it, choose **Find it on this network** or
     **Type the address and code**, enter the six-digit pairing code the
     installer printed, and choose **Connect**. Check that the letters match
     the ones beside your code, which confirms it's your server, then choose
     **They match**. Setup goes on by itself.
   - If the code didn't work, run `virtues pair` in a terminal on your server
     for a new one.
   - If you don't have a server yet, choose **I don't have a server yet**. Your
     iPhone can't be your server, which needs a computer that stays on. At
     **Virtues starts on a computer**, choose **Send the link** to send the
     downloads page to your computer, and set Virtues up there. Keep the
     iPhone open on that page: it looks for your server on your network and
     shows **Connect** when it finds it. You can also scan the code the
     computer's Setup shows at **Add your phone**. For the install itself, see
     [Install Virtues on Linux](/docs/setup/install) or
     [Install Virtues on a Mac mini](/docs/setup/install-mac-mini).
3. **Choose how Virtues looks.** At **How should Virtues look?**, pick the
   appearance and the background, then choose **Continue**. You can change
   both later in Settings.
4. **Connect your AI.** At **How should Ada think?**, choose
   **A Virtues subscription** or **Your own AI**. For your own AI, see
   [Bring your own AI](/docs/understand/byo-ai).
5. **Let Virtues collect from this iPhone.** At **Add this iPhone**, choose
   **Turn on** for each thing you want to share: Location, Health, Microphone,
   Photos, Contacts and Calendar. Allow each one when iOS asks. Before the
   microphone turns on, confirm what it records.
   Your last two weeks of Health and photos go to your server right away.
   Older history, such as earlier years of Health and the rest of your photo
   library, goes while your iPhone charges on Wi-Fi, usually overnight. If
   it hasn't finished after a few days, your iPhone also sends small batches
   while Virtues is open.
6. **Pair your Mac.** At **Add your Mac**, choose **Pair a Mac** to see the
   address and code to type into the Mac app.
7. **Add your accounts.** At **Add your accounts**, choose **Connect** beside
   each account you use, then **Continue**.
8. **Import your AI chats.** At **Import your AI chats**, choose
   **Request export** for ChatGPT or Claude. When the export arrives by email,
   choose **Choose a file** and pick the zip. The ChatGPT export can take
   days.
9. **Meet Ada.** Name your assistant, say what it should call you, and say
   where home is. Virtues fills in what it can from the mail you send and
   your phone's places, so check each one. Then choose **Read my week**.
10. **Meet yourself.** Your server reads your last week and writes each day
    down. When it's done, Virtues opens on the page for what brought you
    here. To go in sooner, choose **Open Virtues now**: your server keeps
    reading, and Virtues tells you when your week is ready. If your server
    hasn't received enough yet, choose **Skip for now**, and Virtues tells
    you when it's ready.

Steps 5 to 8 can wait. Choose **Skip for now**, or **Continue** with nothing
added, and finish them later from Devices and Sources.

---

## Pair your iPhone from a paired computer

To pair your iPhone from a Mac you've already paired, open Devices in the
Virtues app on the Mac, choose **Add a device**, then **An iPhone**. Or, during
the Mac's Setup, use **Add your phone**. Either way, the Mac shows two
codes: the first gets the app, and the second pairs it. On your iPhone, install
the app, choose **Connect to my server**, then **Open the camera**, and scan
the second code. From the Mac app, this works on any network.

Anyone who photographs the second code gets access to your server, so don't
show it on a shared screen. For more, see
[Reaching your server](/docs/operate/reach#pairing-a-device).

If you've already paired another device and connected your AI there, Setup
is shorter on this iPhone: after you scan, it starts at **Add this iPhone**.
When it ends, choose **Open Virtues**. If your other device is still choosing
its AI, this iPhone waits at **Setup is open on another device** until it's
done.
