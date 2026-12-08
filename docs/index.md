---
title: Overview
description: Virtues is a server you run at home that stores the data of your life on your own disk, and the software that turns it into a readable record.
updated: 2026-11-15
---

Virtues is a server you run at home. It pulls in data you already generate,
keeps it in one database on your own disk, and turns it into a record you can
read. It runs on your own Linux machine, one that stays on.

To start, read [what to run it on](/docs/setup/requirements), set up
[inference](/docs/inference), then run the [installer](/docs/setup/install).

## What it does

**It writes up your days.** After a day ends, the server rebuilds it from
evidence (visits, movement, messages, purchases, sleep) into a timeline, then
writes an account of it. A plan with no evidence behind it is marked
_unknown_ instead of being written up as something that happened.

**It keeps a wiki of the people and places in them.** The Sarah in your
calendar, contacts and messages resolves to one person with her own page.

**It answers questions from your data.** The assistant has read-only SQL over
your tables, search over the record, and a sandbox. Its answers come from what
is in your record.

Each day is written after it ends. At the end of Setup, your server also
writes the last week from what your devices and sources have sent
([Meet yourself](/docs/setup/meet-yourself)). `virtues status` shows what is
coming in.

## What leaves the server

Your record stays on your disk, and so does the model that makes it
searchable: the installer refuses to point that model at anything but a local
address. Two things go out. The model that writes your days and answers your
questions receives the relevant part of your record for each request. A
question in chat carries the conversation so far, a short account your server
writes of your circumstances (the time, where you are, today's calendar,
recent people, last night's sleep), your narrative identity, the subjects
you've asked it to avoid, and any records the model asks your server's search
for. That traffic goes through our gateway, which meters the cost, keeps
nothing, and asks every model provider for zero data retention, except for
models marked as not zero retention. A voice recording goes out as audio,
because the model does the transcription. If you point the writing slot at a
model on your own hardware, neither of these leaves your network.

Apart from your record, Setup asks one optional question on its first page:
what brings you to Virtues. If you pick one of its five answers and your
server is linked to an account, your server sends that one answer to our account
service, which keeps it with your account so we can learn who Virtues helps.
Skip the question, or clear the answer in Settings, and nothing is kept.

The Mac app checks GitHub for a newer version of itself. It first checks 5
seconds after it opens, before it is paired with a server, and then every 6
hours. The request carries nothing about you or your server. When a newer
version is listed, the app downloads it from GitHub, about 41 MB, and uses it
after it next restarts.

Nothing comes in. The server opens no inbound port. Your devices reach it by
key, the server keeps the list of allowed keys, and we are not on that list.
The relay forwards encrypted bytes it cannot read.
[Reaching your server](/docs/operate/reach) describes the connection paths. The
[privacy boundary](https://github.com/virtues-os/virtues/blob/main/agents/build/privacy-boundary.md)
covers everything in detail, including what each kind of request sends.

## How to read this manual

These pages are written alongside the software and describe what ships. Pages
marked _soon_ in the sidebar are planned and not written yet.

Every page is plain markdown: append `.md` to any docs URL for the source, and
[`/llms.txt`](/llms.txt) indexes them all for any tool reading on your behalf.
The manual publishes from the release branch, so it describes the version
servers actually run.

Design decisions, audits and measured findings are in the
[repository](https://github.com/virtues-os/virtues). Essays are in the
[Library](/library). Neither is part of this manual.
