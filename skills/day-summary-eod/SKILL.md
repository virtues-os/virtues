---
name: day-summary-eod
description: "Writes the day's page once the day is done: a few sentences on what came of it, or a longer page when something happened."
metadata:
  invoke: assistant
  trigger: cron 0 0 * * * *
  run: day_summary_eod
  models: standard, lite
---

