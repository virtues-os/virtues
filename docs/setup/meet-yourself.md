---
title: Meet yourself
description: The last step of Setup in Virtues, where your server reads your last week, shows what it found and suggests projects to start with.
updated: 2026-11-29
---

Meet yourself is the last step of Setup, after Connections. It starts a
one-time setup pass with the AI you connected, waits while the pass reads,
then shows what it found, then suggests projects to start with.

## When there's little to read

Meet yourself is written from your last week. Before the pass starts, your
server checks whether at least three of those days have enough to write a
page from, and whether anything has come from an iPhone. If not, the page
says **Your server has little to read yet**, names the sources it already
has, and lists what would add the most, each with **Connect**: your iPhone
(sleep, places, favorite photos), your mail, and your bank.

- **Continue with what's here** starts the pass on what your server has.
- **Skip for now** goes into Virtues. Your server writes each day as it
  ends. Once there is enough to read, Virtues starts the pass and tells you
  when Meet yourself is ready, with **Open**.

## While your server reads

The first screen lists what your server is doing, in order:

1. Matching the people across your contacts, calendar and mail.
2. Finding what you're in the middle of.
3. Writing your last week, one day at a time, oldest first. The screen
   says which day is written and which is next.
4. Looking for patterns in your own history.
5. Putting together Meet yourself.

Under the list, a ring for each source you connected shows whether your
server is still reading it. The screen says about how many minutes are
left, usually about fifteen. Choose **Open Virtues now** to go into the
app while it works. Your server keeps going, and when Meet yourself is
ready, Virtues says so with **Open**.

## What your server found

When the pass is done, Meet yourself shows what it made as cards on one
page you can drag around. In a narrow window or on a phone, the cards are
one column you scroll. Choose a card to open what it rests on.

Every line your AI wrote stands beside the record it rests on, so you can
check it at a glance.

**Meet yourself** stands in the middle with a sentence about what your life
is about right now. Under it are the records that sentence rests on, such as
a mail, a calendar entry or a day page, and each opens. A second sentence
says what has run through your life for years, when your server has that
history. Below is your first read: a short piece about your week, written
from your day pages and findings and saved as a page you can keep, edit or
delete.

On one side is your week as pictures, read on your server in code:

- **Your week.** Your calendar as blocks, a column a day from morning to
  night. Each block opens its event.
- **Who you talked with.** The people who wrote to you this week, in name
  order, with their latest message.
- **Sleep each night**, beside your usual range, the middle half of your
  nights in the three months before.
- **When you write.** The hours of the day you send messages, as shade,
  with no numbers.
- **Where you went**, from the places you named, and what's **coming up**
  on your calendar.
- **Your server can't see these yet.** Until your iPhone sends anything,
  a card says what is missing, your sleep, the places you went and your
  photos, with **Connect your iPhone**.

On the other side:

- **What you're in the middle of.** The projects your server suggests from
  your last 30 days, each with the records it rests on.
- **Your server noticed.** Your server looks through your records once more
  for things the other cards don't show. A find shows only when it names a
  record you can open.
- **A line from your days**, word for word.
- **From your favorites.** Photos you marked as favorites on your iPhone,
  newest first, from any year.
- **Places you go back to** and **people who've been around**, from your
  calendar and messages across at least two years.
- **From your own data.** Parts of your own history set side by side, such
  as how you sleep from June to August against December to February, with
  a small chart.

When one side has nothing to show, the other side's cards spread across
both.

What you chose on the Welcome page sets which cards stand first on each
side. Nothing on the page counts or ranks anything you did.

## Start with these projects

Choose **Get started** to see the projects your server suggests, with what
each rests on. Check the ones you want to start. A project you check shows
its first tasks, each from one of the project's records, and you can
uncheck any you don't want. No task has a date. A suggestion that touches
health, grief, money or a habit you may be changing is named in plain
words, never with a diagnosis or a judgment of you.

Choose **Start and open Virtues** to start the projects you checked, with
the tasks you kept, and go to Projects. A project you leave unchecked stays a
suggestion in your Inbox. **Not now** goes into Virtues without starting
any. When your server suggested no projects, the button on the cards reads
**Open Virtues** instead of **Get started**.

## Next steps

Open any day to read its page. From here on, your server writes each day
after it ends. The founder's letter waits in your pages. It is one of three
pages your server makes the first time it starts, and you can edit or
delete it like any other page.

---

## How the setup pass works

Before it writes, the pass matches the people in your contacts, calendar and
mail over the last 90 days and the next 30, so pages and suggestions can name
them. Devices you paired a moment ago are often still sending, so the pass
waits a few minutes at most for those days to arrive. Your server makes your
last 30 days searchable before anything older.

After the days, the pass reads the people and places of your longer history
in code, then writes Meet yourself's two sentences, the first read, the line
from your days and each project's first tasks in one more call, from the day
pages, findings, suggestions and that longer history. It makes no call when fewer than three days
were written and no project was suggested. Then it runs the `meet-yourself`
skill once for the few more finds. The skill searches and queries your
records, and runs only when at least five days were written. It stops after
3 minutes, and its own limit is $0.40. Every card is checked before it is
shown: a line must rest on records that exist, the quote must be in its day
word for word, and nothing may count or rank what you did. A card that fails
is left out.

The pass runs once. If your server restarts partway through, the pass carries
on where it stopped the next time the server starts.

The pages, suggestions and Meet yourself are written with the AI you
connected, and they cost what any other writing with that AI costs. On a
Virtues subscription the spend comes out of your wallet, and auto top-up
works as usual. The findings, the places, the people, the photos, your sleep
and what's coming up are read on your server, in code.

On a Virtues subscription, the pass stops starting new AI work once its
pages, suggestions and Meet yourself together have spent $10 from your
wallet. A page it is already writing is finished, so the pass can end a
little over $10. The skill starts only when its own $0.40 still fits under
the $10. The days the pass did not start are written by your server's hourly
day writer, the way it catches up any day it missed: one day an hour, oldest
first. The most recent day can wait for the next night. Those pages cost what
a nightly page costs and are not part of the $10. The hourly writer takes
only a day it can lay out as a timeline: a few things you did, at least one
of them with a start and an end, such as a calendar event, a visit or a
workout. A day without that, such as one with only messages in it, stays
without a page. If you use your own key or a ChatGPT plan, the pass spends
nothing from your wallet and has no limit. The [privacy boundary](https://github.com/virtues-os/virtues/blob/main/agents/build/privacy-boundary.md)
lists what each part sends to the model provider.
