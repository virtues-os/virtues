# <picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/headings/h1-virtues-dark.svg"><img alt="Virtues" src=".github/images/headings/h1-virtues-light.svg" height="40"></picture>

![Virtues](.github/images/cover.webp)

[Virtues](https://virtues.com) is a self-hosted personal AI that works from the data of your own life. To try it, download the [Virtues app for Mac](https://virtues.com/downloads), which can install the server on your Mac. For lasting use, [install it on a separate server](#install-on-a-separate-server) that stays on 24/7. For help, see the [manual](https://virtues.com/docs).

- [A journal you don't have to write](#day-pages)
- [Answers about your own life, with charts](#assistant)
- [Your data, stored on your own server](#privacy)
- [Data from your iPhone, Mac, Google, bank, and more](#sources)
- [A page for every person and place in your life](#wiki)

[![CI](https://github.com/virtues-os/virtues/actions/workflows/ci.yml/badge.svg)](https://github.com/virtues-os/virtues/actions/workflows/ci.yml)
[![License: MIT + Elastic-2.0](https://img.shields.io/badge/License-MIT%20%2B%20Elastic--2.0-blue.svg)](#license)
[![Discord](https://img.shields.io/badge/Discord-Join%20Us-7289da?logo=discord&logoColor=white)](https://discord.gg/sSQKzDWqgv)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/images/screenshot-dark.webp">
  <img alt="The Virtues app for Mac. On the left, a Day Page for Sunday, September 27 tells the story of that day. On the right, the assistant answers the question How did I sleep last month? with a chart of the hours asleep each night." src=".github/images/screenshot-light.webp" width="100%">
</picture>

*Virtues is early software. Expect bugs. The
[releases page](https://github.com/virtues-os/virtues/releases) lists what's available today.*

## Features

- <a id="day-pages"></a>**A journal you don't have to write**<br>
  Overnight, Virtues writes the story of your day from your location,
  calendar, messages, recordings, and purchases. We call it your Day Page.

- <a id="assistant"></a>**Answers about your own life, with charts**<br>
  Ask how you slept last month, or what you spent on travel this year. The
  assistant looks it up in your own data, gives you the numbers, and draws
  the chart in the reply.

- <a id="wiki"></a>**A page for every person and place in your life**<br>
  Virtues makes a page for each person, place, and organization in your
  data, and can write its article from your data. What you write yourself
  stays as you wrote it. Together these pages are your Wiki.

- **A written report on any question about your life**<br>
  Ask a question that one lookup can't answer, such as what changed in the
  months you slept best. Deep research reads across your data and the web,
  and writes a report with its sources as a page you can keep. It doesn't
  change your data.

- **The AI model you choose**<br>
  Choose the model for everyday work and a stronger one for deep research.
  You can also use your own AI key or a model you run. To compare a
  subscription with your own AI key, see [Pricing](#pricing).

- **Data from your iPhone, Mac, Google, bank, and more**<br>
  You don't enter anything by hand. Your iPhone and Mac send their data to
  your server. Connect an account such as Google, Notion, Strava, or your
  bank once, and Virtues keeps reading from it. [Sources](#sources) lists
  them all.

- **Your data, stored on your own server**<br>
  Virtues stores your data on your own server. To write your Day Pages and
  answer your questions, your server sends the data each request uses to a
  model provider. To learn what data your server sends to other services, see
  [Privacy](#privacy).

## Getting started

To try Virtues, install it on your Mac. For lasting use, install it on a separate server that stays on 24/7.

### Install on your Mac

To try Virtues without a second computer, follow these three steps. The Virtues app installs the server on your Mac. You need macOS 26.2 or later. For every step on a Mac, see [Mac](docs/setup/devices/mac.md).

> [!NOTE]
> Your iPhone can connect to your server only while your Mac is on and awake.
> While your Mac is off, asleep, or closed, your iPhone keeps what it collects
> and sends it later. To connect at any time, follow
> [Install on a separate server](#install-on-a-separate-server).

1. Download the Virtues app for Mac from
   [virtues.com/downloads](https://virtues.com/downloads) and open it.
2. At **Where Virtues runs**, choose **This Mac, for now**, then **Install on
   this Mac**. When prompted, enter your Mac password. If you see a message that
   the released server isn't available for Mac yet, go back and choose **Beta**.
3. Keep your Mac awake until setup finishes.

### Install on a separate server

To set up Virtues on a separate server, follow these two steps. For now, you
need a Linux machine. Before you start, run the checks in
[Prerequisites](docs/setup/prerequisites.md).

**1. Install.** Run this command on that machine:

```bash
curl -sSL https://virtues.com/sh | sudo sh
```

At **How should search run?**, keep the default,
**On this computer's CPU**. To install another way, see
[Install script](docs/setup/install.md).

**2. Pair a device.** Download the Virtues app for Mac or iPhone from
[virtues.com/downloads](https://virtues.com/downloads) and open it. Enter the
six-digit code the installer prints, or scan its QR code. To get a new code,
run:

```bash
sudo virtues pair
```

### Finish setup in the app

After you install, the app opens Setup. Follow these three steps there.

**1. Connect your AI.** Choose a Virtues subscription or your own AI. To
compare them, see [Pricing](#pricing).

**2. Connect your sources.** Add your Mac and iPhone, then connect accounts
such as Google, Notion, Strava, and your bank. For the full list, see
[Sources](#sources).

**3. Meet yourself.** Virtues writes a Day Page for each of your last seven
days. This takes about 15 minutes.

If something isn't working, run `virtues doctor` on your server. It prints
each problem and the command to investigate it.

For more on running a server, see the manual:
[System requirements](docs/setup/requirements.md),
[Install script](docs/setup/install.md),
[Updating](docs/operate/upgrading.md), and
[When something breaks](docs/operate/recovery.md).

We publish the manual at [virtues.com/docs](https://virtues.com/docs). Its source is in [`docs/`](docs/).

## Pricing

| | What you get | Cost |
|---|---|---|
| Virtues on your own machine | The server software and the apps. For AI, you use your own AI key. | Free |
| A Virtues account | You can connect Notion, Strava, and X. You can also connect Google, through our own sign-in, which Google hasn't finished reviewing for reading mail. | Free |
| A Virtues subscription | The AI that writes your Day Pages and answers your questions, plus web search, bank data, maps, places, and a Google sign-in that Google has reviewed for reading mail. | $30 a month |

## Sources

- **Your devices:** iPhone and Mac
- **Accounts you connect:** Google (Gmail and Calendar), Notion, Strava, your bank, GitHub, X, and Instagram
- **Meeting tools:** Fathom, Fireflies.ai, and Granola
- **Files you import:** your Claude and ChatGPT chats, and data downloads from Spotify, Amazon, Discord, and Slack

For what Virtues reads from each source, see [How sources work](docs/setup/sources.md).

## Privacy

1. Virtues stores your data on your own server.
2. To write your Day Pages and answer your questions, your server sends the
   data each request uses to a model provider. On a Virtues subscription, we
   send each request through zero-data-retention pipelines, unless you choose
   a model labeled **Not zero retention**. The model picker in Settings shows
   each model's retention. With your own AI key, your provider's terms apply.
3. Web searches go through our service to a search provider. Bank data
   passes through our service on its way to your server. If you connect
   Google while you have a subscription, its Gmail and Google Calendar data
   pass through our service too. If you connect it without one, your server
   reads them from Google directly. For more, see
   [Where Google mail travels](docs/setup/sources.md#where-google-mail-travels).
4. When your devices can't connect to your server directly, our relay
   forwards the traffic and can't decrypt it. It can see which device keys
   are connected, their IP addresses, and how much traffic passes and when.

## Architecture

Virtues has three parts: the app on your devices, the server you install, and
the services we operate. In the diagram, an arrow points from the part that
starts a request, and the answer comes back the same way.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/images/architecture/architecture-dark.svg">
  <img alt="A diagram of Virtues in four rows. Your devices: the Virtues app for Mac and iPhone. Your server: Core, with Postgres and a file store, and Search. Our services: virtues-api and virtues-atlas. Other companies: model and search providers, Google and your bank, and your AI provider and other accounts. The app connects to your server directly, or through Virtues Relay when it can't. Core sends requests to our services, and connects to some companies directly. Without a subscription, it also connects to Google directly." src=".github/images/architecture/architecture-light.svg" width="100%">
</picture>

## Feedback

- **Feedback in the app.** To tell us what broke, what confused you, or what
  you want, choose **Feedback**, the last row of the sidebar. The Virtues team
  receives your note. You can add a screenshot, your server's recent error
  lines, and an email address for a reply. You can read the error lines
  before you send them.
- **Discord.** To ask a question or talk with other people who use Virtues,
  join [our Discord server](https://discord.gg/sSQKzDWqgv).
- **Security.** To report a vulnerability privately, open the repo's
  **Security** tab on GitHub and choose **Report a vulnerability**. Don't open
  a public issue.

## License

- **The apps and everything around the server** are MIT
  ([LICENSE-MIT](LICENSE-MIT)). That covers the iPhone and Mac apps and their
  interface (`apps/`), the shared crates (`crates/`), the skills (`skills/`),
  the installer and tools, the docs, and the service your server's AI requests
  go through (`services/virtues-api`).
- **The server and our account service** are under the
  [Elastic License 2.0](LICENSE): the server in `virtues-core/`, and the
  account and billing service in `services/virtues-atlas`. You can run, read
  and change the server for free. The license doesn't allow offering it to
  other people as a hosted or managed service.
- **The Virtues name and logo** are not covered by either license. See
  [TRADEMARKS.md](TRADEMARKS.md) for how you can use them.
- **Third-party files keep their own licenses.** That includes the fonts, the
  models and the sounds. For the third-party models and libraries your server
  includes or downloads, see [`THIRD_PARTY_NOTICES.txt`](THIRD_PARTY_NOTICES.txt).
