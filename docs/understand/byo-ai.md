---
title: Bring your own AI
description: Answer with your ChatGPT plan or your own AI provider's key instead of the Virtues subscription, and what changes about where your data goes.
updated: 2026-11-23
---

Your server sends its AI requests through your Virtues subscription unless
you bring your own AI. There are two ways to do that: your ChatGPT plan, for
text, or a key from an AI provider, for everything except web search.

## Use your ChatGPT plan

This is for you if you pay for ChatGPT and want chat, your day pages and the
rest of your server's writing to come from your plan.

1. On a computer with the Virtues app open, find **Use your ChatGPT plan**,
   during Setup or later in Settings under **Models and spending**, then
   **Your own AI provider**. Choose **Continue with ChatGPT**.
2. OpenAI's sign-in page opens in your browser. Sign in, and allow Virtues to
   use your plan. You can rename the app before you allow it.
3. Go back to Virtues. It says **Signed in as** your ChatGPT account's email.
   The first time anyone signs in on your server, it also says **You're
   using your ChatGPT plan**. Choose **Got it**, and no device shows it
   again.

> Not yet tested on real hardware.

## Use your own AI key

This is for you if you have an account with an AI provider or a gateway that
speaks the OpenAI chat-completions format, such as OpenRouter, a LiteLLM
proxy, or a local Ollama.

1. In Settings, open **Models and spending**, then **Your own AI provider**.
2. Enter the **Endpoint** and the **Key**. Fill in **Model names** only if
   your provider names models differently from Virtues.
3. Choose **Check and use it**.

## Next steps

Your assistant can answer now. [Meet yourself](/docs/setup/meet-yourself)
covers the end of Setup.

---

## What your ChatGPT plan covers

While you're signed in, every text job goes to your plan: chat, deep
research, your day pages, thread suggestions, titles and summaries. For each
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

Your server checks the endpoint before it saves the key. It refuses an
endpoint that doesn't answer and a key the endpoint turns down. Plain `http`
works only for an address on your server itself. Transcription sends audio in
the shape the Vercel AI Gateway accepts, so on most other endpoints it fails
with your provider's error.

Your provider's own terms apply to what your server sends. The Usage page
shows tokens for these calls and no price.
