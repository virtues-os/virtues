---
title: How sources work
description: Connect the devices, accounts and exports your Virtues server reads from, on the Sources page.
updated: 2026-12-08
reviewed: 2026-12-08
---

A source is something your server reads from: a device, an account, or an
export you bring in once. Your server keeps what each one sends, and your
assistant answers from it.

1. Open **Settings** and choose **Sources**, on the **Server** line.
2. Under **Add a source**, choose the button beside the one you want:
   **Connect** for an account, **Pair** for an iPhone, **Set up this Mac** for
   a Mac (in the Mac app, and **How to set up** elsewhere), and **Import** for
   past chats and data downloads.
3. For an account, read what your server will read and what your assistant may
   do there. Then choose **Continue to Google** (or the service's name) and
   sign in on its own page.
4. When you return to Virtues, the account is connected and the source moves
   to **Connected**.

Open any source to see what your server reads from it, how its last runs went,
and the accounts or devices connected to it.

## Next steps

If you haven't paired your iPhone yet, follow the steps on the
[iPhone](devices/iphone.md) page.

---

## What each source brings

- **iPhone:** health (including cycle tracking), places, audio, calendar,
  contacts, photos, Apple Wallet and Apple Card transactions, and links you
  share to Virtues. You allow each kind in the app on the phone. For photos:
  - Your server keeps when and where every photo or video was taken.
  - For each favorite, it also keeps a smaller copy (one frame, for a video),
    and a model provider describes it so you can search for what is in it,
    under **Photo favorites** in Storage.
  - The app never reads your Hidden album or shared albums, and the originals
    stay on your phone.
  - If you unfavorite a photo, its copy and description leave your server. If
    you hide or delete it, its place leaves too. A note you wrote stays.
- **Mac:** messages, the apps you use and your browsing, collected by the
  Virtues desktop app. The permissions you grant in System Settings on that
  Mac decide what it may read.
- **Google:** your mail and calendar. Your server brings in your newest mail
  first, then the rest of your mailbox over a day or so. Drafts, spam and
  trash don't come in. A repeating event is stored up to 60 days ahead, and
  each later time it happens is stored as it comes near. An event that
  happens once is stored however far ahead it is. The iPhone's calendar
  follows the same rule.
- **Notion:** your pages and databases.
- **Strava:** your runs, rides and swims.
- **Banks:** spending, balances and investments, through Plaid.
- **Fathom, Fireflies.ai and Granola:** your meetings, each with its
  transcript, summary and attendees, and action items where the tool keeps
  them. You paste a key you make in the tool; its connect window says where.
  Your server reads from the tool directly with that key. Day pages place each
  meeting beside your recordings. Fathom also asks for your email, because its
  key can see meetings shared with your team, and your server keeps only the
  ones you recorded or were invited to. Granola makes keys on its Business and
  Enterprise plans.
- **GitHub:** the repositories you star, with a read-only access token you
  create on GitHub.
- **X:** the posts you bookmark, with their text and links. You sign in on X's
  own page. Your server brings in your 500 most recent bookmarks, then each
  new one as you save it. Older bookmarks don't come in, and neither do a
  post's author or pictures.
- **Instagram:** the posts you save. In the desktop app, you sign in to
  Instagram in a window. On an iPhone or in a browser, you paste its cookies.
- **Past chats:** your conversations from a Claude or ChatGPT export. A newer
  export adds only what is new.
- **Spotify, Amazon and Discord:** a data download you request from each
  service and import here, the same way as past chats.
  - Spotify's extended streaming history brings every song, podcast and
    audiobook you played.
  - Amazon's download brings each item you ordered, without your addresses or
    payment details.
  - Discord's brings the messages you sent, and none from anyone else.
  - The import window says where to request each file. A newer download adds
    only what is new.
- **Spotify's recent plays:** between downloads, your server can add the songs
  you play from an app you make on Spotify's developer site. Open Spotify in
  Sources and choose **Connect your Spotify app**, and follow the steps in the
  window. Spotify asks the app's owner to have Premium and asks you to sign in
  again every six months, and this way does not include podcasts. When you
  sign in, Spotify sends your browser through `auth.virtues.com` on its way
  back to your server, carrying a one-time code that works only with a secret
  your server keeps. Your server then reads from Spotify directly. A later
  download replaces these plays with its fuller record where the two match.
- **Slack:** a workspace export, which only the workspace's admins can make.
  The import window asks for your email in Slack, and your server keeps only
  the conversations you are in. On Slack's free plan, an export reaches back
  90 days.

## Conversations and browsing

Your server groups what you read and write into units you can open:

- **Conversations.** Messages from any source, one conversation per chat
  per day. Each email thread. Each past chat, question by question.
- **Browsing.** The pages you opened, in runs cut where you stopped for
  half an hour or spent a quarter of an hour in another app. A run lists
  its pages in order or by site.

When a conversation from the last two weeks has been quiet for an hour, a
model provider reads its words and the names in it. For a message chat, it
also reads the previous conversation's title and summary, and for an email,
its subject. It reads the names of your projects with a short note of what
belongs in each, and your objects' names with the first line of the sentence
you wrote about each. It writes a title and a short summary, which your server
keeps, and says which of those projects the conversation belongs in, and your
server adds it to them. It also says which of the people, places,
organizations and objects named in it the conversation is about. Their pages
list the conversation with the reason, and if you remove one there, your
server won't link it again.

When a first name could mean more than one person you know, your server picks
the one you share most with the person you were talking to. If none stands
out, it may ask in your Inbox who it was, and your answer holds in your
conversations with that person from then on.

When a message or email conversation you wrote in leaves something for you to
do, it waits in your Inbox as a suggestion for a week after its last turn,
until you add it. A recorded conversation, a chat with your assistant, and mail
you never answered offer none.

A conversation that goes on is read again after its next quiet hour, at most
once every three hours. A message conversation needs three or more messages
first. An email thread you never wrote in is never sent when all of it comes
from automated senders or sits in Gmail's Promotions, Updates, Forums or Social
tabs. A forward, and mail from someone you have written to, is still sent. A
conversation your phone recorded is read the same way from its transcript once
its day is done, if it has two or more voices. A recording with one voice,
such as a memo, is never sent. A recorded conversation opens on its day's
page. Deleting a message, an email or a chat removes what was written from it.

A project also gets the single records that are clearly about it. Every 15
minutes, when a calendar event, a transaction, a saved link, a document or a
favorite photo from the last 30 days is new, a model provider reads the names
of your projects with the note of what belongs in each, and each new record's
kind, date, title and up to 500 characters of its own words. It says which
project a record is clearly about, and your server adds it there with the
reason. Most records belong to no project and are added nowhere. A repeating
calendar event is read once. If it goes into a project, each later time it
happens is added to that project too. If you remove a record your server added
from a project, your server won't add it there again. When you have removed
three or more from a project that has a note, a model provider reads the
project's name, goal and note and the kinds and titles of the records you
removed, and says whether they have something in common. If they do, your
Inbox asks once whether to stop adding records like them, and saying yes
rewrites the note.

When you make a project, a model provider drafts that note from the project's
name, goal and the name of its main link. Your server then looks back once
over the last year. It searches your records itself, and a model provider
reads up to 300 records it found, each as its kind, date, title and up to 500
characters of its own words (for a conversation, its summary), with the
project's name, goal and note. It says which are clearly about the project,
and your server adds those with the reason. An archived project gets nothing,
and with no project nothing is sent.

No model titles or summarizes your browsing runs, and your assistant's search
does not return them. Your own search finds them. Your assistant can still
look up individual page visits with SQL.

## Where Google mail travels

Google asks an app that reads mail to pass its own review, and Virtues has
not finished it yet. Until it has, a Google account connected while you
have a Virtues subscription is signed in through a sign-in service that has
passed it. Each request and answer for that account goes from your server
through `api.virtues.com` and that service to Google, and back. Neither
stores your mail or events. The service keeps the sign-in, and logs each
call's method, status, path and query. Without a subscription, Google signs
in with Virtues' own registration. The sign-in passes through `auth.virtues.com`,
which holds that registration's secret, when you connect and each time it
refreshes. Your server keeps the sign-in and reads from Google itself.

## Tools your assistant can use

Todoist and Linear are listed under **Tools your assistant can use**, and
**Add it by its address** connects another service that publishes an MCP
server you can sign in to. Your server does not sync these. Your assistant
works in them when you ask, and what it reads there is kept in that chat's
history on your server.

## What your assistant can do in Google

Google's page has two switches under **What your assistant can do**:

- **Archive, label and draft mail**. It never sends mail. A draft waits in
  Gmail until you send it, and every change can be undone.
- **Add and change events**. It asks you before it deletes one.

Turning a switch off stops your assistant using those tools in a chat and in
background skill runs. An agent you run yourself from the command line or MCP
isn't stopped by them. The same switches are on your assistant's page in
Settings, **What … can do**, with its other tools.

## When a source needs you

When a sign-in expires or a device loses a permission, the Sources page says
so at the top. When one account needs a sign-in, the page has a
**Sign in to …** button. You fix a device's permission on the device. A
sign-in that runs out keeps what your server already has, and signing in again
picks up from there.

If your subscription ends, your server lets your banks go after 30 days,
because Plaid charges for each linked bank. Sources says so when it
happens, and you can connect them again at any time.

A Google account connected while you had a subscription stops syncing when
it ends. If you renew, it syncs again on its own. After three days without
one, Sources asks you to sign in to it again. The new sign-in uses Virtues'
own registration, and syncing picks up where it stopped.

## Devices

The iPhone and Mac pages in Sources show each paired device: when it was
paired, when your server last heard from it, the version of its app, and
**Unpair**. A Mac's page also lists what it may read. The iPhone's page
lists the places where it records no audio. You set those places from a
place's page, and the recording hours schedule in the Virtues app on the
phone.

**Settings › This device** holds the settings for the device you are using.

## Disconnecting

**Disconnect** on a source's page stops your server reading that account,
and anything that runs from it stops. What your server already has from it
stays. **Unpair** cuts a device off from your server. You can't unpair your
only device.

## Streams and Query

Every stream your server keeps, and how much each holds, is in **Settings ›
Your data › Streams**. **Query**, just below it, reads any table with SQL.
