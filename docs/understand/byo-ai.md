---
title: Bring your own AI
description: Answer with your own AI provider's key instead of the Virtues subscription, and what changes about where your data goes.
updated: 2026-12-08
reviewed: 2026-12-08
---

## Use your own AI key

Virtues works with any AI provider or gateway that uses the OpenAI
chat-completions format, such as OpenRouter, a LiteLLM proxy, or a local
Ollama.

1. In Settings, open **Models and spending**, then **Your own AI provider**.
2. Enter the **Endpoint** and the **Key**. Fill in **Model names** if your
   provider names models differently from Virtues, or if your account can't
   use the models Virtues picks. A Vercel AI Gateway account on free
   credits, or whose team limits models with an allowlist, may refuse them.
   For a small or local model, also set **Context window**, so long chats are
   summarized before they fill it.
3. Choose **Check and use it**.

To stop using your key, choose **Stop using it** on the same page. Your
provider still accepts the key until you revoke it there.

---

## What your own AI key covers

With a key set, every AI call except web search and dictation in a browser
tab goes to your endpoint.

If you fill in any of the **Model names**, fill in **Pictures** and **Audio**
too. Without a model of their own, your server refuses those calls and says
which row to fill in. A blank **Deep research** or **Background work** uses
your **Chat** model.

Your server checks the endpoint before it saves the key, with a one-token
request for your chat model, or Virtues' default model if you left it empty.
It refuses an endpoint that doesn't answer within 20 seconds, and a key or
model the endpoint refuses with error 401 or 403. The message says which one
was refused when your provider's reply says so, and quotes that reply. Any
other error, such as a 404 for a model name, saves the key with a warning
that names the error. If replies then fail, check your model names. Plain
`http` works only for an address on your server itself. Transcription sends
audio in the format the Vercel AI Gateway accepts, so on most other endpoints
it fails with your provider's error.

Your provider's own terms apply to what your server sends. The Usage page
shows tokens for these calls and no price.

## What needs a Virtues account

Your own AI takes your server's AI calls. Some other features go through
Virtues and need your server connected to a Virtues account. To connect it,
open Settings, then **Billing**, and choose **Connect your Virtues account**.
A new email address creates an account, and you don't have to subscribe.

- **With an account,** you can connect Google, Notion, Strava and X.
- **With a subscription,** you also get web search, bank data and Outlook.

Google, Notion, Strava and X let an app read your data only after the app
is registered with them, and Virtues holds those registrations. So you sign
in to each through Virtues' sign-in service at `auth.virtues.com`. The
service hands the sign-in only to the server that started it, and it knows
your server by the key your server got when you connected your account. A
server without an account has no key, so it asks you to connect one before
it opens the sign-in.

After you sign in, your server reads from Notion, Strava and X itself. It
goes back through the sign-in service only to renew a sign-in, because
renewing uses Virtues' registration too. Without a subscription, Google
signs in with Virtues' own registration, which hasn't finished Google's
review for apps that read mail.
[Where Google mail travels](/docs/setup/sources#where-google-mail-travels)
explains the way a subscription signs in.
