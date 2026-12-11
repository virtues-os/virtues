---
title: Glossary
description: The words Virtues uses for the parts of your life it stores - records, days, events, articles, things, projects, tasks, pages, sites, skills - and what each one means.
updated: 2026-11-21
---

Virtues uses one word for each thing. This page defines those words, roughly
in the order you'll meet them.

## The machine

**Server** - the machine in your home running Virtues OS. It stores your data,
runs the processing, and answers your devices. It keeps working when our
services are unreachable.

**Device** - a phone or laptop paired with your server. Each one has its own
key, and the server keeps a list of which keys are allowed. That list is the
only authentication, so there's no password to steal. See
[Reaching your server](/docs/operate/reach).

**Channel** - the release line your server follows, stable or prerelease. See
[Updating](/docs/operate/upgrading).

## What comes in

**Source** - a place where your life is already recorded that the server can
pull from: a calendar, a mail account, a health app, a bank, your phone's
location. Data starts coming in when you connect a source. See
[How sources work](../setup/sources.md).

**Record** - one thing a source observed: a message sent, a place visited, a
song played, a transaction, a heart rate sample, a recording. Records are the
raw material, and the server keeps them unchanged. Everything else is derived
from them and can be rebuilt.

**Lake** - where large files live: recordings, uploads, files. The database
stores the structured data, and the lake stores the files.

## What the server makes of it

Everything in this section is *derived* from your records. It can be
recomputed, which is why rebuilding an index or re-running a day is safe.

**Event** - a bounded stretch of a day: a meeting, a drive, a walk, a meal.
The server assembles events from records that arrive incomplete, out of order,
and sometimes contradicting each other.

**Day** - the main unit you read. A day has its own timeline of events and a
written account of what happened, generated overnight from everything the
server collected.

**Article** - the page the wiki writes about one subject: a day, a year, a
chapter, a person, a place, an organization, a thing or a project. Your server
writes each day's article overnight. Each night it also reads what changed
beneath your other articles, and writes or updates up to ten of them where the
change would alter what they say. For a person, place or organization, choose
Write the article on its page to have it written now. A project's article is
its story, and More on the project has Write its story. Any sentence you write
stays as you wrote it.

**Note** - a smaller observation attached to a subject: a correction, an
assessment, something worth remembering about it.

**Ref** - a link from something the server wrote back to the record it came
from. Refs let you check a claim: when the server tells you something about
your life, the ref shows the record it based that on.

**Wiki** - your encyclopedia, where all of your information is collected. It
is organized by days and their events in one direction, and by people, places,
organizations and things in the other, with articles on both. Your chapters and
narrative identity provide the overall structure.

## What you write about yourself

These are not derived and are never recomputed. The server can write each one
only while it is empty. After that, only you edit it.

**Narrative identity** - your account of who you are, which every model sees as
context: your history, in your own words. It starts from the interview, and
you edit it on its page after that.

**Chapter** - a named era of your life, with rough years, that you give in the
interview. Every day in your record falls inside exactly one chapter, and each
chapter has its own page.

## What you make

One question sorts the first three: can it be finished? If it never can, it is
a thing. If it can, in more than one step, it is a project. If one step
finishes it, it is a task.

**Thing** - something in your life that goes on and can't be finished, and
that isn't a person, a place or an organization: a garden, a bike, guitar. You
name it, and it gets a page in your wiki. That page lists the projects and
tasks you put under it.

**Project** - a folder for something in your life, such as a remodel, a race,
a class or an interest. It needs only a name, and a goal is optional. A
project keeps its chats, pages and files together, and chat inside it answers
from what you collected instead of from your whole record. When you are done
with one, you archive it. Projects can't contain other projects.

**Task** - work that gets done. Most tasks are yours: one step, under a
project, under a thing, or on its own. A task of yours can recur: when you
finish it, the next one is due that long after the day you finished, so one
is open at a time. Your server has tasks of its own, such as keeping an
account in sync, building the search index and making a backup. Each one
starts, does its work and stops, and every run is recorded. Server tasks,
under Your server in Settings, lists them and says when each last ran, so you
can see when one stops working. They never appear in your own list.

**Page** - a document you write. It keeps versions as you go and can be
shared.

## What you can build

**Site** - a page the assistant makes with you from your own data: a chart, a
tracker, a reading list. Ask for one in chat. On a computer it opens in the
side pane beside the chat when your assistant makes or changes it, and the Skills page
lists every one you have made under Yours. A site can keep records
of its own and can refresh on a schedule. Its Options say when it runs, what it may
spend and how its last runs went. A site is private until you share it.

**Skill** - written instructions your assistant follows to do a task the same
way each time, such as preparing you for a meeting or planning a trip. Type
`/` in a chat to start one. Your assistant also picks one up on its own when
what you ask calls for it. The Skills page, which the Skills door in the
sidebar opens, lists the ones you made under Yours and the ones that came with
your server under Virtues. Turn one that came with your server off there, or
open one you made to change it or delete it.

## Terms with specific meanings

**Observed, authored, generated** - the difference between what a sensor
recorded, what a person wrote, and what a model produced. The server never
treats generated text as evidence on its own, which is why generated text
carries refs back to records.

**Derived** - anything the server computed and could compute again: indexes,
events, summaries. Your records are the opposite. They are the only data that
can't be regenerated, and backups exist to protect them. See
[Backup & restore](/docs/operate/backup-and-restore).
