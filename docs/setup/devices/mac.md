---
title: Mac
description: Pair a Mac with your Virtues server, as your first device or a later one.
updated: 2026-11-29
---

The Virtues desktop app needs macOS 26.2 or later.

Note: to pair, your Mac needs to be on the same network as your server, such
as your home Wi-Fi. After pairing, your Mac can reach your server from
anywhere.

## Pair your Mac as your first device

> Not yet tested on real hardware.

1. On your Mac, download the Virtues desktop app from
   [virtues.com/downloads](https://virtues.com/downloads). In the window
   that opens, drag Virtues to Applications, then open Virtues from your
   Applications folder. Setup opens at **What brings you here?** If you like, pick one of the
   five answers. It sets what you see first when Setup ends, at **Meet
   yourself**. Choose **Begin onboarding**.
2. At **Where Virtues runs**, choose where your server is:
   - **Already have a server?**: choose **Find my server** in the band under
     the two cards and go on to step 3.
   - **A separate server**: the page shows the command that installs
     Virtues on a computer that stays on. [Install
     script](/docs/setup/install) explains it. Run it there, then choose
     **Find my server**.
   - **This Mac, for now**, which isn't recommended for lasting use: the
     app installs the server on this Mac. Choose
     **Released** for a tested release or **Early** for a build before it
     is released, which can break. Then choose **Install on this Mac**.
     macOS asks for your password once. The page lists every step of the
     install and checks each one off as it runs, pairs your Mac with the server when it finishes, and goes
     on to step 5. Keep your Mac awake until then. While your Mac sleeps,
     your phone keeps what it collects and sends it later. If the page says
     the released server doesn't run on a Mac yet, go back and choose
     **Early**.
3. At **Find your server**, the app looks for your server on your network.
   If it finds one, it opens **Connect to your server** with the address
   already filled in. If it finds more than one, choose yours. If it finds
   none, choose **Enter address and code**.
4. Enter the pairing code the installer printed, then choose **Connect**.
   You can also paste a whole address line from the installer's output into
   **Address**, which fills in both fields. If the app says the code didn't
   work, it may have expired: run `virtues pair` on your server for a new
   one.
5. When it connects, your server's name appears for a moment. At
   **Introduce yourself**, name your assistant, say what it should call you,
   and say where home is. You can also choose how Virtues looks: light, dark
   or matching your Mac, and a background. From here on, the background you
   pick shows behind Setup. Choose **Continue**.
6. At **Connect your AI**, choose how your assistant thinks:
   - **A Virtues subscription**: choose **Continue to checkout**, enter your
     email, open the link we send, and choose **Attach box**. Checkout then
     opens in your browser, where you confirm. If you already have an
     account, choose **I already have an account**.
   - **Your own AI**: enter its address and key, then choose **Connect my
     AI**.

   [Bring your own AI](/docs/understand/byo-ai) explains your own AI. When
   your AI is connected, choose **Continue**.
7. At **Connect this Mac**, choose **Collect from this Mac**, then **Open
   Full Disk Access**. System Settings opens with `virtues-collector` ready
   to drag into the list. macOS asks for Touch ID or your password to add it.
   Accessibility is optional. Your Mac starts sending your messages, the
   apps you use and the pages you read to your server. Choose **Continue**.
8. At **Connect your phone**, your Mac shows a QR code for the iPhone app to
   scan. [Pair your iPhone from a paired
   computer](/docs/setup/devices/iphone#pair-your-iphone-from-a-paired-computer)
   has the steps. To pair it later, choose **Skip for now**.
9. At **Import your AI chats**, choose **Request export** for ChatGPT or
   Claude. Each export arrives by email, sometimes days later: drop the zip
   anywhere on the page, or choose it in the file field. If you use Hermes
   Agent or OpenClaw, the same step brings in the chats they keep on this
   Mac.
10. At **Add other connections**, connect any other account you use, or
    choose **Skip for now**. You can add more later in Sources. When you move
    on, your server starts writing your last two weeks.
11. At **Meet yourself**, read what your server has found so far.
    [Meet yourself](/docs/setup/meet-yourself) explains the page. Choose
    **Open Virtues**.

You can skip any step between **Connect your AI** and **Meet yourself** and
do it later: your devices from Devices, and chats and accounts from Sources.

Setup lists its steps at the top, starting with **Welcome**. Choose an
earlier step to open it again. On a Mac that is already paired, **Server**
opens **Where Virtues runs** with a line saying this Mac is paired, and
**Continue** goes on.

If you installed over SSH and your network stops devices from seeing each
other, use the `ssh -L` command the installer printed.

---

## Pair your Mac as a later device

If your server already has a paired device, get a code first: run
`virtues pair` on your server, or open Devices on a paired device and choose
**Add a device**. Then pair the same way as above. If your server already has
your names and AI connected, Setup opens only **Connect this Mac**, then
**Open Virtues** takes you into the app. Otherwise Setup picks up at the
first step still to do.
