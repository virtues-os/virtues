---
title: How sources work
description: Connect the accounts and devices your Virtues server reads from - iPhone, Mac, Google, Notion, Strava, banks, meeting notes from Fathom, Fireflies.ai and Granola, GitHub stars, X bookmarks, Instagram saves, past chats, and downloads from Spotify, Amazon, Discord and Slack - and the tools your assistant can use, from the Sources page.
updated: 2026-11-30
---

A source is something your server reads from: a device, an account, or an
export you bring in once. Your server keeps what each one sends, and your
assistant answers from it.

1. Open **Settings**, then **Sources** on the **Server** line.
2. Under **Add a source**, choose **Connect** beside the one you want. A
   device shows **Pair**, and past chats show **Import**.
3. For an account, the window says what your server will read and what your
   assistant may do there. Choose **Continue** and sign in on the service's
   own page.
4. Come back to Virtues. The window says the account is connected, and the
   source moves to **Connected**.

Open any source to see what your server reads from it, how its last runs
went, and the accounts or devices connected to it.

## Next steps

Pair your phone with [Connecting your devices](devices.md) if you haven't
yet. Your iPhone sends more than any account.

---

## What each source brings

- **iPhone:** health, places, audio, calendar, contacts and photos, sent by
  the Virtues iPhone app. You allow each kind in the app on the phone. For
  every photo or video in your library, your server keeps when and where it
  was taken. For each one you favorite, it also keeps a smaller copy of the
  picture (one frame, for a video), and a model provider describes it so you
  can search for what is in it, under Photo favorites in Storage. The app
  never reads your Hidden album or shared albums, and the originals stay on
  your phone. Unfavorite a photo and its copy and description leave your
  server. Hide or delete it and its place leaves too. A note you wrote
  stays.
- **Mac:** messages, the apps you use and your browsing, collected by the
  Virtues desktop app. What it may read depends on the permissions you grant
  in System Settings on that Mac.
- **Google:** your mail and calendar. A repeating event is stored up to 60
  days ahead, and each later time it happens is stored as it comes near. An
  event that happens once is stored however far ahead it is. Outlook's and
  the iPhone's calendars follow the same rule.
- **Notion:** your pages and databases.
- **Strava:** your runs, rides and swims.
- **Banks:** spending, balances and investments, through Plaid.
- **Fathom, Fireflies.ai and Granola:** your meetings, each with its
  transcript, summary and attendees, and action items where the tool keeps
  them. You paste a key you make in the tool; its connect window says where.
  Your server reads from the tool directly with that key. Day pages place
  each meeting at its time beside your recordings. Fathom also asks for your
  email in Fathom, because its key can see meetings shared with your team,
  and your server keeps only the ones you recorded or were invited to.
  Granola makes keys on its Business and Enterprise plans.
- **GitHub:** the repositories you star, with a read-only access token you
  create on GitHub.
- **X:** the posts you bookmark, with their text and links. You sign in on
  X's own page. When you connect, your server brings in your 500 most recent
  bookmarks, then each new one as you save it. Older bookmarks don't come in,
  and neither do a post's author or pictures.
- **Instagram:** the posts you save. In the Mac app you sign in to Instagram
  in a window. In a browser you paste its cookies.
- **Past chats:** your conversations from a Claude or ChatGPT export. A newer
  export adds only what is new.
- **Spotify, Amazon and Discord:** a data download you request from each
  service and import here, the same way as past chats. Spotify's extended
  streaming history brings every song, podcast and audiobook you played.
  Amazon's download brings each item you ordered, without your addresses or
  payment details. Discord's brings the messages you sent; it has no one
  else's. The import window says where to request each file. A newer
  download adds only what is new.
- **Spotify's recent plays:** between downloads, your server can add the
  songs you play from an app you make on Spotify's developer site. Open
  Spotify in Sources and choose **Connect your Spotify app**; the window
  lists the steps. Spotify asks the app's owner to have Premium and asks you
  to sign in again every six months, and this way does not include
  podcasts. When you sign in, Spotify sends your browser through
  `auth.virtues.com` on its way back to your server, carrying a one-time
  code that works only with a secret your server keeps. Your server then
  reads from Spotify directly. A later download replaces these plays with
  its fuller record where the two match.
- **Slack:** a workspace export, which only the workspace's admins can make.
  The import window asks for your email in Slack, and your server keeps only
  the conversations you are in. On Slack's free plan an export reaches back
  90 days.

## Conversations and browsing

Your server groups what you read and write into units you can open:

- **Conversations.** Messages from any source, one conversation per chat
  per day. Each email thread. Each past chat, question by question.
- **Browsing.** The pages you opened, in runs cut where you stopped for
  half an hour or spent a quarter of an hour in another app. A run lists
  its pages in order or by site.

When a conversation from the last two weeks has been quiet for an hour, a
model provider reads its words and the names in it, the names of your
projects with a short note of what belongs in each, and your objects'
names with the sentence you wrote about each. It writes a title and a short
summary, which your server keeps, and says which of those projects the
conversation belongs in, and your server adds it to them. It also says which of the people, places, organizations and objects
named in it the conversation is about. Their pages list the conversation
with the reason, and if you remove one there, your server won't link it
again. When a first name could mean more than one person you know, your
server picks the one you share most with the person you were talking to. If
none stands out, it may ask in your Inbox who it was, and your answer holds
in your conversations with that person from then on. When a message or email conversation leaves something for you to do, it
waits in your Inbox as a suggestion until you add it. A conversation that
goes on is read again after its next quiet hour, at most once every three
hours. A message conversation needs three or more messages first, and an
email thread only automated senders wrote to is never sent. A conversation
your phone recorded is read the same way from its transcript once its day is
done, if it has two or more voices; a recording with one voice, such as a
memo, is never sent. A recorded conversation opens on its day's page. Deleting a
message, an email or a chat removes what was written from it.

A project also gets the single records that are clearly about it. Every 15
minutes, when a calendar event, a transaction, a saved link, a document or
a favorite photo is new, a model provider reads the names of your projects
with the note of what belongs in each, and each new record's kind, date,
title and first words. It says which project a record
is clearly about, and your server adds it there with the reason. Most
records belong to no project and are added nowhere. A repeating calendar
event is read once. If it goes into a project, each later time it happens
is added to that project too. If you remove one from
a project, your server won't add it there again. When you have removed
three or more, a model provider reads the project's name, goal and note
and the kinds and titles of the records you removed, and says whether they
have something in common. If they do, your Inbox asks once whether to stop
adding records like them, and saying yes rewrites the note.

When you make a project, a model provider drafts that note from the
project's name, goal and main link. Your server then looks back once over
the last year: it searches your records itself, and a model provider reads
the kind, date, title and first words of up to 300 it found, with the
project's name, goal and note, and says which are clearly about the
project. Those are added with the reason. An archived project gets nothing,
and with no project nothing is sent.

No model titles or summarizes your browsing, and your assistant's search
leaves it out. Your own search finds it.

## Where Google mail travels

Google asks an app that reads mail to pass its own review, and Virtues has
not finished it yet. Until it has, a Google account connected while you
have a Virtues subscription is signed in through a sign-in service that has
passed it. Each request and answer for that account goes from your server
through `api.virtues.com` and that service to Google, and back. Neither
stores your mail or events, and the service keeps the sign-in. Without a
subscription, Google signs in with Virtues' own registration, and your
server keeps the sign-in and reads from Google itself.

## Tools your assistant can use

Todoist and Linear are listed under **Tools your assistant can use**, and
**Add it by its address** connects another service that publishes an MCP
server you can sign in to. Your server does not sync these. Your assistant works in them when
you ask, and what it reads there is kept in that chat's history on your
server.

## What your assistant can do in Google

Google's page has two switches under **What your assistant can do**:

- **Archive, label and draft mail.** It never sends mail. A draft waits in
  Gmail until you send it, and every change can be undone.
- **Add and change events.** It asks you before it deletes one.

Turning a switch off stops your assistant using those tools in a chat and
in sites that run on their own. The same switches are on your assistant's
page in Settings, **What … can do**, with its other tools.

## When a source needs you

When a sign-in expires or a device loses a permission, the Sources page
says so in a sentence at the top, with the button that fixes it. A sign-in
that runs out keeps what your server already has, and signing in again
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
place's page, and the nightly schedule in the Virtues app on the phone.

**Settings › This device** holds the settings for the device you are using.

## Disconnecting

**Disconnect** on a source's page stops your server reading that account,
and anything that runs from it stops. What your server already has from it
stays. **Unpair** does the same for a device.

## Streams and Query

Every stream your server keeps, and how much each holds, is in **Settings ›
Your data › Streams**. **Query** on the same page reads any table with SQL.
