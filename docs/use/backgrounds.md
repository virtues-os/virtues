---
title: Backgrounds
description: Choose the picture on a new chat in Virtues - a style that changes each day, one collection, one picture, one of your sites, or none - and what your server downloads when you pick a style.
updated: 2026-12-11
---

The picture a new chat shows is a setting. It follows you to every device, and
each picture has a version for Light and one for Dark.

1. Open **Settings › Appearance › Background**.
2. Pick **Plain** for no picture, or a style. Until you pick one, a new chat
   shows Watercolors, a different painting each day.
3. Under the style, pick **Each day** or one collection. When a collection
   has more than one picture, pick **Each day** or one picture under it.

Under **Plain**, **No tint** leaves a new chat bare. **Dawn**, **Sage**,
**Slate** and **Dusk** put a soft tint along its bottom.

A choice that stops above one picture shows a different picture each day.
It changes at midnight and does not repeat until every picture in it has
shown.

**Dots** and **ASCII** are drawn by the app itself, so they need no
download. Each draws a scene along the bottom of a new chat. ASCII draws
it in characters and has five scenes: Mountains, Sea, Fields, Dunes and
City. Dots draws it as dots of different sizes and has twelve: those five,
Pines, Lake, Moonrise, Tree in a meadow, Ringed planet, Planetary system
and Spaceship. The scenes move slowly: the mountains drift past, the waves
roll, the grass leans in the wind, the planets go round their sun and the
city's windows light up. Both use the color of your text and stay still
when Reduce motion is on.

**Gradients** are drawn by the app too. Each is soft color with a fine
grain that fills a new chat with no fade, and none of them moves. There are
eight: Ember, Tide, Apricot, Meadow, Orchid, Glacier, Twilight and Sand.
Each has its own colors for Light and for Dark.

One picture from each **Watercolors** collection comes with Virtues too, in
Light and Dark, so you can pick Watercolors during setup, before your server
can download anything. Once your Virtues subscription lets it download, your
server downloads the rest of Watercolors on its own, usually before setup
ends, or the next time you open Virtues or the backgrounds. Your choice then
covers every painting.

The button in the bottom right corner of a new chat does the same things
from there. On a phone, open the chat's menu and choose **Change
background**. When your background changes daily, the arrows show the picture
before or after for the rest of the day, and **Keep this picture** makes
today's picture your setting. When you chose one picture, the arrows choose
its neighbor in the collection instead. A scene of Dots or ASCII and a tint
of Plain stand alone, so there the arrows choose the next scene or tint. The row of collections switches
between them. The button also sets the theme: **Light**, **Dark**,
**System** (Match system) or **Daylight** (Follow the day, which is Light
from sunrise to sunset).

The picture shows only on a new chat, and behind the Inbox when nothing is
waiting on you. Chats and other pages are plain. On a computer, a new chat
you open in the side pane is plain too, with no button in its corner.

## Use one of your sites as the background

A site can fill the space behind a new chat instead of a picture. Under the
styles, **Your sites** lists the sites you made, then the ones that came with
your server. Pick one, and a new chat opens on top of it. You can click and
use the site wherever the headline, the message box and the tiles are not in
the way. The button in the corner shows the site's name.

The site opens the way it does on its own page: in a frame that can read
your records only through the site's own read-only access, and that can
reach no address but your server's. Choosing it sends nothing new off your
server. The site opens again when you switch between Light and Dark, so it
can match. A site decides for itself whether it moves, so one that animates
keeps animating when Reduce motion is on, unless it was made to stop.

## Next steps

Read [Reaching your server](../operate/reach.md) to see how your phone and
laptop load these pictures from your server.

---

## What your server downloads

Dots, ASCII, Gradients, the tints under Plain and the first picture of each Watercolors
collection are part of Virtues. Until you pick a style, a new chat uses only those, so your server
asks Virtues for nothing to show it. Every other style is downloaded by your
server the first time you pick it, and the card shows its size before you do.

- **What is sent:** when an app opens the backgrounds, your server asks
  Virtues for the list of styles if its copy is a day old, and at most once
  an hour while it cannot get one. It asks for a style's archive when you
  pick the style, for Watercolors once it can if you picked them before it
  could, and again when Virtues publishes a newer version of a
  style you have. These requests carry your server's Virtues key, as every
  request to Virtues does, so Virtues can tell which account downloaded
  which style. They carry nothing from your records, and the service that
  answers them writes nothing about them to its logs.
- **What comes back:** one archive per style, about 100 MB, the same for
  everyone. Your server checks its size and checksum before it installs
  anything, and refuses an archive that does not match.
- **Where it goes:** `backgrounds/<style>` in your server's data folder:
  `/var/lib/virtues/backgrounds/<style>` on Linux, or
  `/usr/local/var/virtues/backgrounds/<style>` on a Mac.
  Your phone and laptop load the pictures from your server, or the
  Watercolors that come with Virtues from their own copy, never from Virtues.

A downloaded style stays on your server until you delete its folder, and
keeps showing while a newer version downloads. A server with no Virtues
subscription cannot download styles; it keeps the ones it has and offers
Plain and its tints, Dots, ASCII, Gradients and the Watercolors that come with Virtues.
