---
name: session-cut
description: "Groups your messages, email and AI chats into conversations and gives each finished one a title and summary. Groups your browsing into runs."
metadata:
  invoke: none
  trigger: after entity-resolution, after chat-import, cron 0 */15 * * * *
  run: session_cut
  models: lite
---
