# Inbox, Tasks and Threads: one home each

**Status:** open. Slices 0 to 7 are done, and slice 8 is built without Apple
push. All of it is committed on `wave` and in the prereleases from
`v0.2.0-staging.25` (tags read 2026-12-01); no stable release carries it, and
this plan records no run of slice 8 on a device or in the Mac app. Slice 9 is
blocked on Slack. Written 2026-11-30.

**Changed on 2026-12-02:** the owner decided that tasks are in the Inbox and
there is no Tasks page. Pills at the top of the Inbox filter it by kind of
item, and a filter on the left shows every task, including the ones set for
later. That replaces rule 1's "A task lives in Tasks", decision 1, the Tasks
door in decision 2, decision 3 and the Tasks row of decision 4. Threads are
projects, and a project has no state. The words are in the
[ontology](../build/ontology.md) and the decisions are in
[threads-plan.md](threads-plan.md#the-model-from-2026-12-01). The Inbox
with tasks is designed in
[project-page-plan.md](project-page-plan.md#tasks-in-the-inbox). The rest of
this page is not yet rewritten for them.

## The three rules

1. **Everything has a home.** A task lives in Tasks. An insight lives on its
   thread. A message lives with the person who sent it.
2. **The Inbox shows a thing while it waits on you.** It leaves when you
   answer it, or when life answers for you.
3. **You correct the Inbox from the item itself.** There is no settings page
   to learn first.

The design is on a Claude Design canvas, "Inbox, Tasks, Threads" (private to
the owner). Every board uses invented data.

## Decided

All on 2026-11-30 unless dated.

1. **Homes.** Tasks live in Tasks. Threads, and the insights about them, live
   in Threads. An Inbox item names its home and links to it.
2. **The sidebar.** The doors read Create, Inbox, Tasks, Pages, Wiki,
   Bookmarks. Active threads stay listed below. Clicking the "Threads"
   heading opens the Threads page; its chevron folds the group.
3. **A task enters the Inbox on its day.** A task for tomorrow, or with no
   date, is only in Tasks.
4. **Views go to the home of what they draw.** Inbox: List. Tasks: List,
   Table, Calendar, Map. Threads: List and Graph. The Letter was removed on
   2026-12-01 (fb6f583b1), and `/inbox?view=letter` opens the List.
5. **An item page shows the thing itself.** A message shows its last few
   messages, an email the email, an invite the event. No server-written
   headline sits above it.
6. **Why an item is here lives behind a ⋯ menu** at the top right of every
   item page, with the controls that change it.
7. **No checklist of kinds.** You shape the Inbox by correcting it from an
   item ("Don't bring messages from Maya").
8. **The first sources** are texts and iMessage, Slack, email and calendar.
   Discord is out.
9. **Items clear themselves** when life settles them: you replied, you
   answered the invite, you did what a suggestion asked, or it stopped
   mattering.
10. **The row is quiet at rest.** The most common answer and Later show only
    on the row under the pointer and on the selected row. E gives the answer
    and H is Later. Rejected: the answer only on the item's page, and the
    answer and Later on every row.
11. **Which messages count: rule B** (2026-12-01). See below.
12. **Which items send a notification** (2026-12-01), the owner's words:
    "Keep these four". Your server needing a look, a message that asks you
    something (rule B) from the last day, an invite you have not answered for
    today or tomorrow, and a reminder you set, come due in the last day. Mail
    and insights wait for the Inbox. 2026-12-09, the owner: "No pushes for
    texts". A message that asks you something waits in the Inbox and sends
    no notification: it reached your server after the phone had already
    shown it, often after you had replied.

## The design

### What waits on you

| Thing | Comes in when | Leaves when |
|---|---|---|
| Your task | its day arrives, or a reminder fires | you check it off or set it for later |
| A message or email | someone is waiting on your reply | you reply anywhere your server can see, or you mark it done |
| An invite | you have not answered it and it is still ahead | you answer it anywhere, or it passes |
| An insight | your server writes it | you open it and move on |
| A suggestion or question | your server raises it | you answer it, or it stops applying |
| A server problem | only you can fix it | it is fixed |

A task you did not finish stays until you check it off or set it for later.
Its past date reads as a plain date with no mark. An insight has no button;
reading it is the act, and it stays on its thread's page. A result from the
assistant is no longer a kind of item: agent tasks were removed on
2026-11-29.

The list is flat, with no headings. It folds after ten rows with "Show the
rest", and no row shows a count. The item page settles the item with as many
answers as the thing has. A message or email has Open in Messages (or Mail),
Done and Later; Done is for a reply your server cannot see.

Later is the same on every item: pick a time, the item leaves, and it comes
back then. On a task it is a reminder and the due date does not move.

The ⋯ menu starts with one sentence ("Here because Maya is linked to
Marathon in April."), then the "Don't bring…" controls.

### Three places to change what comes

1. The ⋯ menu on an item, and its row's right-click menu: "Don't bring…" for
   that person, that thread, or the whole kind.
2. A person's page: "Bring all of it" brings every new email from them, even
   in a conversation you never wrote in. Mail that never comes in has no row
   to right-click, so the person's page is where this is set. It covers mail
   only; messages keep rule B.
3. Settings, on the assistant's page: "What you told your Inbox" lists the
   rules, each with Remove.

A bring rule wins over a rule for the whole kind or a thread. A rule that
keeps out one person or sender wins over a bring rule. Adding a rule for one
person removes the opposite rule for them, and Undo puts it back. There are
no switches per source. The per-thread switch and the assistant's switch for
suggestions stay where they are.

### Which messages count

"The last word is theirs" is true of most finished conversations and would
fill the Inbox. "The sender is linked to an active thread" is true of few
people and would leave it empty.

**Rule B.** A message conversation is waiting on you when it is one-to-one,
its last message is theirs and arrived in the last seven days, you have
written in it before, and one of their messages since your last reply has a
question mark or starts as a request (`ASKS` in `api/inbox.rs`: "can you",
"could you", "would you", "will you", "please", "pls", "let me know", "lmk",
"are you", "do you", "did you", "when", "what", "where", "should").

Rule A (B without the last test) was dropped because many of the
conversations it raises never needed a reply. B misses a request with neither
mark ("Call me when you're free"). A model's judgment (C) was not run, since
it sends message text to a model; it needs a row in
[privacy-boundary.md](../build/privacy-boundary.md) first.

**Mail:** the conversation's last message was received in the last seven
days, and you have sent a message in it before or a bring rule names its
sender. **Invites:** `response_status` is `needsAction` and the event is
still ahead. A thread link decides an item's home and order, never whether it
comes in.

## Open decisions

1. **A captured task with no date** comes to the Inbox once. Built as the
   default.
2. **More calendar items:** an event someone else moved or cancelled, and two
   of your events that overlap. Default yes to both. Not built.
3. **How a self-cleared item leaves.** Default: no toast, and one history
   line at the item's home ("Left your Inbox: you replied in Messages"). The
   line is not built.
4. **Order.** Built as the default: tasks for today, people waiting, then
   what your server noticed.
5. **Which items send a notification.** Decided; see Decided 12.
6. **Live Slack.** Waiting-on-a-reply needs a live connection, and Slack's
   limit for apps outside its Marketplace makes a live sync unusable.
   Default: do the Marketplace review after iMessage, email and calendar
   ship.
7. **The old List plan.** Default: delete
   [inbox-list-plan.md](inbox-list-plan.md) and move what is still true here.

## Slices

Web paths are under `apps/web/src/lib`, server paths under
`virtues-core/src`.

0. **Measure which messages count.** Done 2026-12-01: rules A and B were
   counted on a private copy, read-only. The numbers stay out of this repo.
1. **Nav and homes.** Built. `InboxView.svelte` takes a `home` (`inbox`,
   `tasks`, `threads`) that picks its views, route and saved keys;
   `TasksView` and `ThreadsView` draw it. `/task/{id}` opens the task on its
   own page. Routing is tested in `tabs/homes.svelte.test.ts`.
2. **Waiting on you.** Built. `api/inbox.rs` works out messages, mail and
   invites on each read, so an item clears itself. `app_inbox_marks`
   (migration 0142) keeps Done and Later by item key. Routes:
   `GET /api/inbox/waiting`, `POST …/:key/done`, `POST …/:key/later`,
   `DELETE …/:key/mark`.
3. **The Inbox rule.** Built. `inboxItems` in `inbox/items.ts` builds the
   flat list, `waitingStore` loads what waits, and `WaitingDetail.svelte` is
   the page of a message, an email or an invite. Not built: a thread's own
   "Bring to my Inbox", and answering an invite from Virtues (Open goes to
   the calendar).
4. **Threads.** Built. A Threads row's line is the newest live insight, else
   the next open task, else what you wrote for where it stands. `ThreadList`
   lists a thread's insights above its tasks, marked "In your Inbox" until
   set aside (`GET /api/notes?set_aside=true` reads the rest).
5. **Suggestions withdraw themselves.** Built. `suggestions::spawn` runs
   `withdraw_settled` every five minutes and ends a suggestion as `withdrawn`
   (migration 0143) with one sentence in `withdrawn_reason`. Not built:
   showing that reason on the thread's page.
6. **Why, and what you told it.** Built. Migration 0144 adds
   `app_inbox_rules`, 0145 adds `is_bring`; `/api/inbox/rules` lists, adds
   and removes. `dontBringChoices` in `inbox/rules.ts` fills the ⋯ menu and
   the row menu. Rules cover messages, mail and invites.
7. **The phone.** Built. In a narrow pane an item opens under its row. A
   waiting row pulled right is Done and pulled left opens Later. Done is the
   right swipe so a swipe never leaves the app.
8. **Notifications.** Built without Apple push. `api/notices.rs` and
   `GET /api/inbox/notices` list the four kinds, each keyed like its thing;
   rules, Done and Later apply. The Mac app's tray loop asks every minute
   (`apps/web/src-tauri/src/main.rs`) and falls back to `/api/attention` on
   an older server. The phone asks on each upload that delivered records
   (`apps/web/plugins/reach/src/notices.rs`, `NoticePoster.swift`).
   - Rules a change must keep: the first poll after launch shows only your
     server's problems; a key notifies again only after an hour gone; more
     than three at once are one notification with no count; the phone never
     asks for permission (the Connection card does).
   - Limits: with recording off, or the app paused or swiped away, the phone
     shows nothing until it opens. A notice can be five minutes late, fifteen
     on cellular or Low Power Mode.
   - Left: Apple push (phase 2 of [reminders-plan.md](reminders-plan.md),
     which has the order of the entitlement steps), and a tap that opens the
     item.
9. **Slack, live.** Blocked on Slack's Marketplace review (open decision 6).

## Traps

- **The message query** reads one conversation at a time by its index. A
  version over one shared CTE was too slow to use on a large record.
- **Slack today is a workspace export**
  ([more-sources-plan.md](more-sources-plan.md)), which cannot say who is
  waiting on you now.
- **Messages reach the server through the Mac collector.** A reply sent from
  the phone is seen only once the Mac has synced it.

## Considered and left out of the slices

A suggested reply carried into Messages ("Sunday at 8 works"). It needs a
model to read the conversation, so it waits on the same privacy decision as
rule C.

## What each persona gets

Narrative seeker: insights stay on the thread's page as sentences, and a
message's page shows the conversation in its own words. Quantified self: an
insight keeps its dates and figures, and Table and Calendar sit with the
tasks. Tech prosumer: keys for every answer, and the Graph in Threads.
Recovery: no counts, no ages on people waiting, no overdue marks. Data
sovereign: the ⋯ menu says why each item is there, and Settings lists every
rule you made.

## How to test

Use invented people and threads (Maya, Nick, David Okafor; Moving, Marathon
in April). Seed a dev database with a conversation that ends on their
question, one that ends on their thank-you, one that ends on your words, a
group conversation and an unanswered invite. Add your reply to the seed and
check that the item is gone on the next read.
