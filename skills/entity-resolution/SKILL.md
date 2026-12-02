---
name: entity-resolution
description: "Matches your messages, email and calendar to the people in them, your location to the places you stayed, and your payments to the businesses you paid."
metadata:
  invoke: none
  trigger: after ios-ingest, after mac-ingest, after google-gmail-sync, after outlook-mail-sync, after google-calendar-sync, after outlook-calendar-sync, after plaid-transactions-sync, after slack-import, after discord-import, cron 0 30 4 * * *
  run: entity_resolution
---
