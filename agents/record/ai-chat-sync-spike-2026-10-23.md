# AI chat sync spike, 2026-10-23

Can the server keep a live copy of the owner's chats on claude.ai, ChatGPT
and Grok by replaying each web client's requests with the owner's session
cookies, the way `x_bookmarks_sync` keeps X bookmarks? Each site's internal
API was mapped from a signed-in browser page. The same endpoints were then
called with curl and no cookies, from a Mac and from a server.

## Result

| Site | A plain HTTP client gets | Can the server replay it? |
|---|---|---|
| claude.ai | `403` with `cf-mitigated: challenge` | No |
| chatgpt.com | `403` with `cf-mitigated: challenge`, on `/backend-api/*` and `/api/auth/session` | No |
| grok.com | `401` JSON, `No credentials presented` | Yes, as far as tested |

The challenge was the same from the Mac and from the server, so the kind of
IP address is not the cause. Cloudflare answers before the request reaches
the site and without reading cookies. Passing it from a script means
imitating a browser to defeat bot detection, and we do not build that.

claude.ai and ChatGPT can therefore be read only from inside a real browser
session ([browser.md](browser.md)). An export file through `chat_import`
remains the way to load a full history.

## What was built from it

- `grok_chats_sync` was built on 2026-10-26 and removed on 2026-11-20 with
  the Sources redesign. It never ran against a real account, so Grok's
  cookie names, paging and sort order are unobserved.
- `virtues_helpers::conversations` remains, and `chat_import` writes
  through it. A message is keyed by the site's conversation and message
  ids, so an export import and a live sync cannot write a message twice.
- `data_content_conversation` has no title or model column, so keeping
  either needs a migration.

## Rules for a sync

- Keep the owner's turns and the assistant's final replies in full. Drop
  reasoning, tool calls, tool output and code-interpreter blocks.
- claude.ai and ChatGPT list chats by last update, newest first. Walk pages
  until a chat whose update time is already stored, then fetch only the
  newer ones.
- An edit or a retry makes a branch. Walk parents back from the current
  leaf to keep the version the owner sees.
- Fail the run on a `401` or `403`, on an empty first page with no prior
  sync, and on a body without the expected array. None of them may be
  recorded as "no new chats".

## API shapes

### claude.ai

- Auth is the `sessionKey` cookie (`httpOnly`, a 28-day expiry when read).
- `GET /api/organizations` lists organizations. The one whose
  `capabilities` includes `chat` has the chats.
- `GET /api/organizations/{org}/chat_conversations?limit=&offset=` lists
  chats by `updated_at`. Each item has `uuid`, `name`, `model`,
  `is_archived`, `is_temporary`, `created_at`, `updated_at` and
  `current_leaf_message_uuid`.
- `GET …/chat_conversations/{uuid}?tree=True&rendering_mode=messages`
  returns `chat_messages[]`, each with `uuid`, `parent_message_uuid`,
  `sender` (`human` or `assistant`), `created_at` and `content[]` (typed
  blocks).
- Not exercised: paging past one page, and block types other than `text`.

### ChatGPT

- The login cookie is `__Secure-next-auth.session-token` (a 90-day expiry
  when read). `GET /api/auth/session` returns a bearer `accessToken` that
  lasts 240 hours, and every `/backend-api/*` call needs it.
- **A missing bearer returns `200` with an empty list.**
- `GET /backend-api/conversations?offset=&limit=&order=updated` returns
  `{items, total, limit, offset}`. `total` did not
  match the items paged through, so page until a short page.
- Archived chats need `&is_archived=true`. Project chats are listed
  separately and their shape is unverified.
- `GET /backend-api/conversation/{id}` returns a `mapping` of nodes (`id`,
  `parent`, `children`, `message`) and `current_node`.
- `message.author.role` is `user`, `assistant`, `tool` or `system`.
  `content.content_type` was `text`, `multimodal_text`, `code`, `thoughts`
  or `reasoning_recap`.
- Times are Unix seconds. claude.ai and Grok use ISO strings.

### Grok

- Auth is by cookie.
- `GET /rest/app-chat/conversations?pageSize=` returns `{conversations,
  nextPageToken}`. Each conversation has `conversationId`, `title`,
  `createTime` and `modifyTime`.
- `GET /rest/app-chat/conversations/{id}/response-node?includeThreads=true`
  returns `responseNodes[]` with `responseId`, `parentResponseId` and
  `sender`.
- `POST /rest/app-chat/conversations/{id}/load-responses` with
  `{"responseIds": [...]}` returns `responses[]`. The useful fields are
  `responseId`, `parentResponseId`, `sender`, `message` and `createTime`.
