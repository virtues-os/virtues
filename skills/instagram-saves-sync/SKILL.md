---
name: instagram-saves-sync
description: Files the posts you save on Instagram with your bookmarks.
metadata:
  invoke: none
  trigger: "every day between 07:00 and 10:00 and between 20:00 and 23:00"
  run: instagram_saves_sync
  source: instagram
  websites: instagram.com cdninstagram.com fbcdn.net facebook.com
  settings: username (text, "")
  limit: 600 seconds
  writes: content_bookmark
---

