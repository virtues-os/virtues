---
title: Bring your own AI
description: Answer with your own AI provider's key instead of the Virtues subscription, and what changes about where your data goes.
updated: 2026-12-02
---

Your server sends its AI requests through your Virtues subscription unless
you bring your own AI: a key from an AI provider, for everything except web
search.

Signing in with a ChatGPT plan isn't offered for now. If your server is
already signed in to one, Settings shows it under **Models and spending**,
then **Your own AI provider**, with **Sign out**, and the sections below
about your ChatGPT plan still apply.

## Use your own AI key

This is for you if you have an account with an AI provider or a gateway that
speaks the OpenAI chat-completions format, such as OpenRouter, a LiteLLM
proxy, or a local Ollama.

1. In Settings, open **Models and spending**, then **Your own AI provider**.
2. Enter the **Endpoint** and the **Key**. Fill in **Model names** if your
   provider names models differently from Virtues, or if your account can't
   use the models Virtues picks. Some Vercel AI Gateway accounts can't.
3. Choose **Check and use it**.

## Next steps

Your assistant can answer now. [Meet yourself](/docs/setup/meet-yourself)
covers the end of Setup.

---

## What your ChatGPT plan covers

While you're signed in, every text job goes to your plan: chat, deep
research, your day pages, project suggestions, titles and summaries. For each
kind of work, your server picks a model from your plan's list: the one
Virtues would use anyway when your plan offers it, otherwise the first model
in OpenAI's list.

A ChatGPT plan can't make pictures or take audio. Image generation and
transcription use your own AI key if you set one, otherwise your Virtues
subscription. With neither, your server refuses them and says why. Web search
always goes through your Virtues subscription.

Using your plan here counts against your plan's usage limits. On ChatGPT
Plus, the five-hour limit is shared by ChatGPT and every other app that uses
your plan. When a limit is reached, the reply says so and links to ChatGPT's
usage settings. Your server doesn't switch that request to your subscription.

## Where your data goes with your ChatGPT plan

Your server sends each text request from your server to OpenAI's Responses
API, signed in as your ChatGPT account. It's the same content the request
would send through your subscription, such as the question and the records
it reads. Each request goes with `store: false`, which OpenAI requires for
plan use and which means the response isn't saved for later retrieval through
the API.

These requests aren't covered by the zero data retention your Virtues
subscription asks model providers for. OpenAI's Sign in with ChatGPT
documentation doesn't say how long OpenAI keeps them. Using your plan gives
you a choice of vendor and bill. It doesn't make your requests more private.
While your plan answers, or while its sign-in has ended, the model list in
Settings leaves out the retention and training details, because they describe
requests through your Virtues subscription.

Your server keeps your sign-in in its encrypted credentials, with the
account's email and the list of models your plan offers. The Usage page
records the tokens each request used, and no price, because your plan
doesn't report one.

## How the ChatGPT sign-in works

The sign-in ends at `127.0.0.1:1455` on the computer running the browser, so
the Virtues app on that computer receives OpenAI's reply and passes it to
your server. Your server exchanges it for tokens and checks OpenAI's
signature on the sign-in itself. The tokens never pass through the app.

Your server renews the sign-in as it uses it. The sign-in ends if you
disconnect Virtues in ChatGPT's settings, or if your server goes more than 30
days without using it, for example while it's switched off. Until you sign
in again or choose **Sign out**, replies say to sign in again, and text work
waits.

Choosing **Sign out** in Settings asks OpenAI to end the session and deletes
the tokens from your server. Text goes back to your own AI key, if
you set one, or to your subscription. Your server keeps the registration
with OpenAI, so the next sign-in reuses it.

## What your own AI key covers

With a key set, every AI call except web search goes to your endpoint. If
you also use your ChatGPT plan, text goes to the plan and your key takes
image generation and transcription.

Your server checks the endpoint before it saves the key, with a one-token
request for your chat model, or Virtues' default model if you left it empty.
It refuses an endpoint that doesn't answer, and a key or model the endpoint
turns down. The message says which one was turned down when your provider's
reply says so, and quotes that reply. Plain `http`
works only for an address on your server itself. Transcription sends audio in
the shape the Vercel AI Gateway accepts, so on most other endpoints it fails
with your provider's error.

Your provider's own terms apply to what your server sends. The Usage page
shows tokens for these calls and no price.

## What needs a Virtues account

Your own AI takes your server's AI calls. Some other things go through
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
