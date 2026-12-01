# Inbox, Tasks and Threads: one home each

**Status:** open. Slices 1 and 4 are built on `wave` (2026-11-30), slice 0 is
done and slices 2, 3, 5, 6 and 7 are built (2026-12-01), with slice 6's
"Bring all of it"; slice 8 is built without Apple push; slice 9 is not
started. Written 2026-11-30 against `wave`, and revised the same day
after an audit of the first draft.

Today the Inbox is the only home for tasks and insights. It lists every open
task by time, holds Triage and "Your server", and carries six views. Tasks,
threads and insights each need editing, ordering, history and deleting, and one
list cannot do that cleanly for three kinds of thing.

## The three rules

1. **Everything has a home.** A task lives in Tasks. An insight lives on its
   thread. A message lives with the person who sent it.
2. **The Inbox shows a thing while it waits on you.** It leaves when you
   answer it, or when life answers for you.
3. **You correct the Inbox from the item itself.** There is no settings page
   to learn first.

The rest of this plan follows from those three.

The design was drawn on a Claude Design canvas, "Inbox, Tasks, Threads"
(private to the owner). Every board on it uses invented data.

## Decided

All on 2026-11-30.

1. **Homes.** Tasks live in Tasks. Threads, and the insights about them, live
   in Threads. An Inbox item names its home and links to it, so it can be
   found again after it leaves. Linear, GitHub, Slack and Apple split it the
   same way.
2. **The sidebar.** The doors read Create, Inbox, Tasks, Pages, Wiki,
   Bookmarks. The active threads stay listed below the doors. Clicking the
   "Threads" heading opens the Threads page, archived threads included. This
   brings back a Tasks door, which was removed on 2026-11-16.
3. **A task enters the Inbox on its day.** A task due today comes in that
   morning. A task for tomorrow, or with no date, is only in Tasks.
4. **Views go to the home of what they draw.** Inbox: List and Letter. Tasks:
   List, Table, Calendar, Map. Threads: List and Graph. No view is deleted.
5. **An item page shows the thing itself.** A message shows the last three or
   four messages as a conversation. An email shows the email. An invite shows
   the event. No server-written headline and no "Messages, Sunday 6:12 pm"
   line sits above it.
6. **Why an item is here lives behind a ⋯ menu** at the top right of every
   item page, with the controls that change it.
7. **No checklist of kinds.** You shape the Inbox by correcting it from an
   item ("Don't bring messages from Maya").
8. **The first sources** are texts and iMessage, Slack, email, and calendar.
   Discord is out.
9. **Items clear themselves.** Anything a source or your server put in the
   Inbox leaves on its own when life settles it: you replied in Messages, you
   answered the invite in Google Calendar, you did what a suggestion asked
   for, or it stopped mattering.
10. **The row is quiet at rest.** The most common answer and Later show only
    on the row under the pointer and on the selected row, where they take the
    place of the thread's name. E gives the answer and H is Later. Two other
    versions were drawn and set aside: the answer only on the item's page,
    and the answer and Later on every row.

## What the app has today

**Sidebar.** `stores/sidebarDoors.svelte.ts` ships five doors (Create, Inbox,
Pages, Wiki, Bookmarks). The Inbox door's saved id is `threads`. A door missing
from a saved arrangement takes its shipped place, so adding one needs no
migration. `components/sidebar/panels/HomePanel.svelte` draws the active
threads under a "Threads" group heading, which folds the group when clicked.
`/threads` opens `ThreadsView.svelte` (Active and Archived tabs) and has no
sidebar row. There is no `/tasks` route; `/task/{id}` deserializes to `/inbox`.

**Inbox.** `components/tabs/views/InboxView.svelte` (about 1,700 lines) draws
List, Table, Calendar, Graph, Map and Letter. `lib/inbox/items.ts` builds one
list (`buildItems`) from every open task, the notes (insights) and the
attention items, then `listSections` groups it: Triage first (questions,
suggested threads, tasks with no home), then the arrangement (Time, Threads,
People or Places), then "Your server". A section shows its first eight rows
and "Show all" opens the rest (`SECTION_SHOWN`). Today holds anything for
today or earlier, so an unfinished task stays there. The Letter looks a day, a
week or a month ahead (`LETTER_RANGES`).

**Later.** A task takes reminders (`app_task_reminders`,
`tasks/reminders.ts`). A future reminder hides the task from the Inbox until
it fires. The task's due date does not move. Nothing else in the Inbox can be
set aside.

**Insights.** A note can be dismissed (`notesStore.dismiss`).
`components/threads/ThreadPage.svelte` already reads its thread's notes
(`notesStore.about('/thread/{id}')`).

**Messages, mail and calendar on the server.**
- `data_communication_message`: one row per message, with `channel`,
  `from_identifier`, `is_read`, `is_group_message`, and `metadata.is_from_me`.
  `data_message_session` groups messages into conversations.
- `data_communication_email`: `direction` is `sent` or `received`, plus
  `is_read`. `data_email_session` groups mail into conversations.
- `data_calendar_event`: `response_status` holds your answer to an invite.
  Google Calendar write scopes are live on the proxy
  ([google-write-access-plan.md](google-write-access-plan.md)). Whether
  answering an invite is wired has not been checked.
- Slack is imported from a workspace export
  ([more-sources-plan.md](more-sources-plan.md), slice 5). An export is not
  live, so it cannot say who is waiting on you today.
- Messages reach the server through the Mac collector. A reply sent from the
  phone is seen only once the Mac has synced it.

**Suggestions.** The morning pass writes `app_suggestions` rows with a key and
a gate ([thread-agent-plan.md](thread-agent-plan.md)). Nothing withdraws an
open suggestion when it stops applying. That plan places suggested threads in
"the Inbox's Triage section", which this plan removes.

**Switches that exist.** A thread has "Suggestions and insights: On / Off",
and Settings → Assistant has one switch for all suggestions.

## The design

### What waits on you

| Thing | Comes in when | Leaves when |
|---|---|---|
| Your task | its day arrives, or a reminder fires | you check it off or set it for later |
| A message or email | someone is waiting on your reply (see "Which messages count") | you reply anywhere your server can see, or you mark it done |
| An invite | you have not answered it and it is still ahead | you answer it anywhere, or it passes |
| An insight | your server writes it | you open it |
| A suggestion or question | your server raises it | you answer it, or it stops applying |
| A result | the work you asked for is ready | you accept it or send it back |
| A server problem | only you can fix it, such as signing in again | it is fixed |

A task you did not finish stays until you check it off or set it for later.
Its past date reads as a plain date with no mark.

An insight asks nothing of you, so it has no button. Reading it is the act: it
leaves the Inbox once you open it and stays on its thread's page.

### The list

A flat list with no section headings. A row is its mark, its title, and its
thread's dot and name when it has a thread. A task's mark is its ring, so it
can be checked off from the row. A message row leads with the person's name in
gray, then their words.

The list folds after about ten rows with "Show the rest", as sections do
today. Nothing that waits on you is hidden without a way to see it, and the
row never shows a count.

When the list is empty, the left side says "Nothing is waiting for you." and
lists what is coming back later. The right side says "Your Inbox is empty."

### The item page

The page shows the thing itself. You settle the item from its page, with as
many answers as the thing has: Yes, Maybe and No for an invite, Accept and
Send back for a result, Add and Not now for a suggestion. The row carries the
most common answer and Later.

A message or email has Open in Messages (or Mail), Done, and Later. Done is
for a reply your server cannot see, such as one given in person or by phone.

### Later

Later works the same on every item: pick a time, the item leaves, and it comes
back then. On a task it is a reminder, as today, and the task's due date does
not move. On anything else it is stored by the item's key. The person sees one
Later.

### The ⋯ menu

At the top right of every item page. It starts with one sentence, "Here
because Maya is linked to Marathon in April.", then the controls: Don't bring
messages from Maya, Don't bring messages for this thread, Don't bring messages
waiting on a reply.

### Three places to change what comes

1. The ⋯ menu on an item, and its row's right-click menu: "Don't bring…".
2. A person's page: "Bring all of it" brings every new email from them, even
   in a conversation you never wrote in. Mail that never comes in has no row
   to right-click, so the person's page is where this is set. It covers mail
   only; messages keep rule B.
3. Settings → Inbox, which lists what you have told your Inbox, newest first,
   each with Remove. It starts empty.

A bring rule wins over a rule for the whole kind or a thread, so "Don't bring
mail" with "Bring mail from David" brings only David's. A rule that keeps out
one person or sender wins over a bring rule. Adding a rule for one person
removes the opposite rule for them, and Undo puts it back.

There are no switches per source. Turning a whole kind off is a rule made from
the ⋯ menu, and it shows in the Settings list like any other. The per-thread
switch and the Assistant switch that exist today stay where they are.

### Which messages count

Two simple rules fail in opposite directions:

- "The last word is theirs" is true of most finished conversations, which
  just stop. It would fill the Inbox.
- "The sender is linked to an active thread" is true of very few people,
  because linking is rarely used, and it leaves out family. It would leave the
  Inbox empty.

Three rules were measured on a private copy of a real record (slice 0): A
(the last word is theirs, the conversation is one-to-one, you have written to
this person before, and it is recent), B (A, and a question or request since
your last reply), and C (A, and a model judges it). C was not run, since it
would send message text to a model.

**The rule, decided 2026-12-01: B.** A message conversation is waiting on you
when all of these hold:

- it is one-to-one,
- its last message is theirs and arrived in the last seven days,
- you have written in it before,
- and one of their messages since your last reply has a question mark, or
  starts as a request ("can you", "could you", "would you", "will you",
  "please", "pls", "let me know", "lmk", "are you", "do you", "did you",
  "when", "what", "where", "should").

A was dropped because many of the conversations it raises never needed a
reply. B misses a request with neither a question mark nor one of those
openings ("Call me when you're free"); if that matters, C can be added later
on the morning pass, with a row in
[privacy-boundary.md](../build/privacy-boundary.md) first.

**Mail, by default:** a mail conversation is waiting on you when its last
message was received in the last seven days and you have sent a message in
that conversation before. "The last word is theirs" alone raises every
newsletter.

**Invites:** an event whose `response_status` is `needsAction` and that is
still ahead.

A thread link decides an item's home and its place in the order. It does not
decide whether the item comes in.

### Tasks

Every task, under Today, This week, Later, No date, and a folded Done. The
arrange menu (Time, Threads, People, Places) moves here unchanged. The task
page keeps its History. A task due today shows in both Tasks and the Inbox; it
is one task seen from two places.

### Threads

The Threads page lists active threads with one line each: the next task, or the
newest insight. A thread's page lists its insights above Tasks and Folder. An
insight you have not opened yet says "In your Inbox".

A suggested thread is an Inbox item like any other suggestion. The thread
state that [thread-agent-plan.md](thread-agent-plan.md) calls Triage means
"suggested, and waiting in the Inbox"; its text changes when slice 3 lands.

### The Letter

The Letter reads the same items as the List, so it is a letter about today.
Its Week and Month ranges go. The people waiting on you have a part of their
own, "Waiting on you": "Maya wrote “Does Sunday still work?”", "David
Okafor wrote back about the lease.", "Nick invited you to dinner on
Saturday." Each names the item as a link, as the rest of the letter does.

## Open decisions

Each has a default, which is what gets built if nothing else is said.

1. **A captured task with no date.** It is not due today, so by rule 2 it
   would only be in Tasks. Should it come to the Inbox once? For example, "Buy
   stamps" typed with no date appears once with File and Later. Default: yes,
   once.
2. **More calendar items.** Beyond invites, should an event someone else moved
   or cancelled ("Nick moved dinner to 8 pm") and two of your events that
   overlap come in? Default: yes to both.
3. **How a self-cleared item leaves.** Default: no toast and no mark; the
   item's home gets one history line, "Left your Inbox: you replied in
   Messages".
4. **Order.** Default: your tasks for today first, then people waiting on you,
   then what your server noticed, each group in your thread order.
5. **Which items send a notification.** Decided 2026-12-01, the owner's
   words: "Keep these four". Your server needing a look, a message that asks
   you something (rule B) from the last day, an invite you have not answered
   for today or tomorrow, and a reminder you set, come due in the last day.
   Mail and insights wait for the Inbox. The narrower default before it
   (reminders, and messages only from people marked "Always notify me") is
   dropped.
6. **Live Slack.** Waiting-on-a-reply needs a live connection, and Slack's
   limit for apps outside its Marketplace makes a live sync unusable. Default:
   do the Marketplace review after iMessage, email and calendar ship.
7. **The old List plan.** [inbox-list-plan.md](inbox-list-plan.md) describes
   the List's sections that slice 3 replaces. Default: delete it when slice 3
   lands, and move anything still true into this plan.

## Slices

0. **Measure which messages count.** On a private copy of a real record, read
   only, count how many items candidates A, B and C would raise on an ordinary
   day. The numbers go to the owner and stay out of this repo; this plan
   records only the rule that was chosen.
   **Done 2026-12-01.** A and B were counted, read-only and as counts only.
   B was chosen (see "Which messages count"). No message text was read.
1. **Nav and homes.** Web only, and safe to ship alone. Add a `tasks` door to
   `DOORS` with the check-circle glyph, after Inbox. Add a `tasks` tab type at
   `/tasks` and a `TasksView` that reuses `InboxList`, `InboxTable`,
   `InboxCalendar` and `InboxMap` over every open task, with the arrange menu.
   `/task/{id}` deserializes to `/tasks`. The sidebar's "Threads" heading
   opens `/threads`; its chevron folds. `ThreadsView` gains a List / Graph
   switch using `InboxGraph`. `InboxView` keeps List and Letter. Remove the
   `TODO(2026-11-19)` in `InboxView` about moving `ThreadsView` onto it, which
   this replaces.
   **Built 2026-11-30.** `InboxView` takes a `home` (`inbox`, `tasks`,
   `threads`) that picks its views, its route, its title and the keys it
   saves choices under (`tasks_arrange`, `tasks_folded`,
   `tasks_default_view`). `TasksView` draws it with `home="tasks"`, which
   leaves out notes, questions, suggestions and what your server needs.
   `ThreadsView` draws it with `home="threads"` at `/threads?view=graph`.
   The phone's door bar has Tasks too. An old link to `/inbox?view=calendar`
   (or table, map, graph) opens the Inbox's List. Routing is tested in
   `lib/tabs/homes.svelte.test.ts`. Checked in the browser with invented
   tasks and threads.
2. **Waiting on you.** Server. A route, `GET /api/inbox/waiting`, works out
   the message, email and invite items with the rules in "Which messages
   count". Because it
   works them out on each read, an item clears itself as soon as its condition
   stops holding. Done and Later on these items need storage keyed by the
   item; claim a migration number when this slice starts. The route also
   returns the last few messages of each conversation from the session
   tables.
3. **The Inbox rule.** Web. A new `inboxItems` in `lib/inbox/items.ts` builds
   the flat list from "What waits on you"; `listSections` stays for Tasks. The
   chosen row. An insight leaves when opened (`notesStore.dismiss`). The item
   pages, the ⋯ menu, the fold after ten rows, the empty state, and the Letter
   over today's items. Slices 2 and 3 release together, so the Inbox gains
   messages in the same release that takes the rest of your tasks out of it.
   **Slices 2 and 3 built 2026-12-01.** `api::inbox` works out messages
   (rule B), mail and invites on each read; `app_inbox_marks` (migration
   0142) keeps Done and Later by item key; the routes are
   `GET /api/inbox/waiting`, `POST …/:key/done`, `POST …/:key/later` and
   `DELETE …/:key/mark`. The message query reads one conversation at a
   time by its index, which keeps it well under a second on a real
   record's size; a version over one shared CTE took minutes. On the web, `inboxItems` builds the flat list,
   `waitingStore` loads what waits, `WaitingDetail` is the page of a
   message, an email or an invite, and a row's answer and Later show on
   the row you point at and the chosen row. An insight is set aside, with
   no toast, once you move from it. The Letter reads only today's list.
   Not built: a thread's own "Bring to my Inbox" (a person's is built with
   slice 6), the ⋯ menu's controls (slice 6 adds them; the menu holds the
   reason only), answering an invite from Virtues (Open goes to the calendar).
4. **Threads.** One line per thread on the Threads page. Insights above Tasks
   on the thread page, marked "In your Inbox" until opened.
   **Built 2026-11-30.** A Threads row's line is the thread's newest live
   insight (with its mark), else its next open task and that task's day,
   else what you wrote for where it stands. `ThreadList` draws an
   "Insights" heading above the tasks: the live insights about the thread,
   each marked "In your Inbox", then the ones you set aside, read from
   `GET /api/notes?set_aside=true`, in a quieter color. A row opens the
   insight's page. "In your Inbox" means "not set aside" until slice 3
   makes opening an insight the act that clears it. Checked in the browser
   with invented threads, tasks and insights.
5. **Suggestions withdraw themselves.** The morning pass re-checks each open
   suggestion against its gate and withdraws one whose condition no longer
   holds, writing the history line from open decision 3.
   **Built 2026-12-01.** The re-check runs in a server loop every five
   minutes (`suggestions::spawn`), not only in the morning pass, so a
   suggestion leaves soon after life settles it. `withdraw_settled` ends an
   open suggestion as `withdrawn` (migration 0143) when you added a task
   like it yourself, you filed its record yourself, its thread ended or was
   deleted, or its moment passed. The reason is kept in one sentence in
   `withdrawn_reason`. Not built: showing that reason on the thread's page.
6. **Why, and what you told it.** Each item carries a `why` sentence and its
   subjects (person, thread, kind). A rules table holds what you told your
   Inbox; the route and `inboxItems` apply it. Settings → Inbox lists the
   rules with Undo.
   **Built 2026-12-01.** Migration 0144 adds `app_inbox_rules` (kind, and
   any of person, sender, thread); `api::inbox` drops what a rule covers
   and lists, adds and removes rules (`/api/inbox/rules`). Each waiting
   item carries its `sender` so a rule can name someone your server does
   not know. On the web, `dontBringChoices` gives the ⋯ menu and the row
   menu "Don't bring … from {person}", "… for {thread}" and the whole
   kind; the toast's Undo removes the rule; Settings → Assistant lists the
   rules with Remove. Rules cover messages, mail and invites; insights and
   suggestions keep the controls they had. **"Bring all of it" built
   2026-12-01:** migration 0145 adds `is_bring` to `app_inbox_rules`; a
   bring rule names mail and one person or sender. The person page's
   Contact list has an Inbox row with "Bring all of it" and Stop.
7. **The phone.** The Inbox in the phone's layout, where most messages get
   answered: swipe one way for the answer and the other for Later, and Open in
   Messages as a link into the Messages app.
   **Built 2026-12-01.** In a narrow pane, as on a phone, a message, an
   email or an invite opens under its row (a compact `WaitingDetail`) with
   its last turns, Open, Done and Later; tapping it again closes it. A
   waiting row swipes like a task's: pulled right it is Done, pulled left
   its Later times open. Done is the right swipe, not Open, so a swipe
   never leaves the app; Open in Messages is one tap inside the row.
   Also done with it: the Letter's week and month code is gone, the Letter
   has its "Waiting on you" part, a note from your server that starts with
   a name keeps the name's capital in the Letter, and a waiting row's
   right-click menu opens again (it had two items with one id, and the
   menu failed to draw). A check of the build against the canvas and a
   review on 2026-12-01 fixed: the thread page's tasks get a "Tasks"
   heading under the insights; the Letter ends a quoted request with a
   period, says "today", "tomorrow", a weekday or a date for an invite, and
   writes the changes your server suggests as their own sentences; a
   person's mail is found whatever case their address is stored in; a rule
   for one person beats a bring rule; mail you asked to bring offers only
   "Don't bring mail from …"; the person page's line reads every rule that
   touches their mail.
8. **Notifications.** One list on your server of what is worth a
   notification, shown by the Mac and the phone, with Apple push as a later
   second way to deliver the same list.
   **Built 2026-12-01, without Apple push.** `api::notices` and
   `GET /api/inbox/notices` list the four kinds decided in open decision 5, each
   keyed like its thing, so a new message is a new notice and a settled
   thing drops off. Your Inbox rules, Done and Later apply. The Mac app's
   tray loop asks every minute (it asked `/api/attention` every five
   before) and shows what is new; the first poll after launch shows only
   your server's problems, so a restart does not buzz for yesterday's
   message, and a key notifies again only after an hour gone, since one
   failed check can drop a problem that is still true. Against a server
   without the route it falls back to `/api/attention`. More than three at once are one notification with no
   count. The phone has no open connection in the background, but while it
   records it uploads every few minutes, so each upload that delivered
   records asks for the list on the same connection before it parks, inside
   the time iOS gave the wake (`plugins/reach/src/notices.rs`), and hands it
   to `NoticePoster.swift`. It keeps the keys it has shown, seeds on its
   first list, shows nothing while the app is open, marks the list seen as
   the app goes to the background, removes a delivered notice whose thing
   settled (never one of your server's problems), clears the summary once
   none of what it summed up remains, and never asks for permission (the
   Connection card does). An all-day invite reads "today" or "tomorrow",
   with no time. The list skips mail and conversation turns, which it would
   throw away. Limits:
   with recording off, or the app paused or swiped away, the phone shows
   nothing until it opens; a notice can be up to five minutes late, fifteen
   on cellular or Low Power Mode; a tap opens the app, not the item.
   Not run on a device or in the Mac app yet.
   **Left:** Apple push, which needs Push turned on for the app in Apple's
   developer portal before `aps-environment` goes into the entitlements,
   and a route that signs a push (phase 2 of
   [reminders-plan.md](reminders-plan.md)); a tap that opens the item.
9. **Slack, live.** After open decision 6. Blocked on Slack: the app's
   Marketplace review.

## Considered, not in the slices

**A suggested reply.** Open in Messages could carry a draft, such as "Sunday at
8 works", written from what your server knows about your Sunday. Virtues would
send nothing; the person sends it from Messages. It needs a model to read the
conversation, so it waits on the same privacy decision as candidate C.

## What each persona gets

- **Narrative seeker:** insights stay on the thread's page as written
  sentences, and the Letter is a short letter about today.
- **Quantified self:** an insight's page keeps its dates and figures, and
  Table and Calendar sit with the tasks.
- **Tech prosumer:** an Inbox that can be emptied in a few minutes, keys for
  every answer, and the Graph in Threads.
- **Recovery:** no counts, no ages on people waiting, no overdue marks; a past
  date reads as a plain date. Items leave quietly.
- **Data sovereign:** the ⋯ menu says why each item is there, and Settings
  lists every rule you made. If a model ever reads message text for this, the
  privacy boundary says so before it ships.

## How to test

Each slice's tests use invented people and threads (Maya, Nick, David Okafor;
Moving, Marathon in April). For slice 2, seed a dev database with invented
conversations: one where the last word is theirs and asks something, one that
ends with their thank-you, one where the last word is yours, one group
conversation that does not name you, and an unanswered invite. Then add your
reply to the seed and check that the item is gone on the next read.
