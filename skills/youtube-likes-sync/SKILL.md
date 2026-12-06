---
name: youtube-likes-sync
description: Files the videos you like on YouTube with your bookmarks.
metadata:
  invoke: none
  trigger: "cron 0 30 9,21 * * *"
  run: youtube_likes_sync
  source: youtube
  writes: content_bookmark
---
