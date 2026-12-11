# About this chat: what a chat named, cited, made and sent out

**Status: slice 1 built on 2026-10-29.** The page renders at
`/chat/<id>?view=context` (`chat/ContextViewPanel.svelte`, with its body in
`chat/about/InThisChat.svelte` and the transcript read in
`chat/about/inThisChat.ts`). No button, menu item or shortcut that opens it
is found in the code since 2026-11-15 (8d2313e54). Slices 2 to 5 are not
built.

Decided 2026-10-29: no panel. A per-pane panel docked on the right edge was
built on 2026-10-28 and removed the next day. It read as a second sidebar
inside the page, and the window has no rail (design.md, The shell). What a
chat touched is a page of its own, opened beside the chat.

## What the page shows

One page per chat, in groups: **Mentioned** (what you attached or
@-mentioned, then what the replies named), **Sources** (the records and web
pages the replies cite, with "Also read, not cited" folded under them),
**Made here** (maps, charts, tables, pages, sites, tasks), **Left your
server** (the model and its provider, then every web search, browse and image
model call; always drawn), and **How it ran**, folded (messages, model,
tokens, cost, Compact).

The page lists only what the transcript carries and never runs a model pass
of its own, so a chat opened next week rebuilds the same page. No count shows
above the fold: a long list ends in "Show all", and the counts in How it ran
stay folded.

## Traps

- A page appears once. A reply cites it as `/record/app_page/<id>` and a
  mention names it `/page/<id>`, so `inThisChat.ts` keys every page as
  `/page/<id>`.
- `identityOf` keeps the opened label for a `?view=` route, so the tab does
  not take the chat's title.
- A row opens in a new tab beside the page, so the chat in the other pane
  stays put. The header of `InThisChat.svelte` describes the rest: "Show in
  the chat", the hover echo and the remembered folds.

## Slices

1. **Built.** The page as above.
2. **Cards and maps.** A record row opens its `RefCard` in place of a tab;
   map pin emphasis; tinting the message for rows with no link (a chart, a
   search).
3. **One answer.** Clicking an answer's status label (`ThinkingBlock.svelte`)
   opens the page filtered to that turn.
4. **Local models.** When a slot points at a local model, the page says the
   answers stayed on the server. The web app has no flag for that yet.
5. **Phone.** The page as a sheet over the chat.

## Open questions

- What opens the page, now that the info button, ⌘⌥B and the chat menu's
  "About this chat" are gone.
- `CLAUDE.md` now rules out marking work as on or off your server anywhere a
  person looks. The "Left your server" group and slice 4 were written before
  that rule, and whether they stay is the owner's call.
- Whether a page gets the same treatment ("About this page"), replacing the
  backlinks (`pages/ReferencesPanel.svelte`).
- Whether Made here lists page edits a chat made, or only what it created.
- Provider names come from the stored `provider` string with its first letter
  capitalized ("Deepseek"). The gateway's display names would be better.

## Who it is for

Narrative seeker: the chat keeps its full width. Quantified self: every
chart, map and table the chat made is in one list. Tech prosumer: rows and
the chat's links light each other. Recovery: no counts. Data sovereign: the
page names the model's provider and every outside call.
