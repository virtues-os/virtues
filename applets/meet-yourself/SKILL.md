---
name: meet-yourself
description: Looks through your last two weeks for a few things the rest of Meet yourself does not show, at the end of Setup.
allowed-tools: sql_query semantic_search
metadata:
  invoke: none
  limit: $0.4 per run, 3 minutes
  model: standard
  icon: ri:sparkling-line
---
<meet_yourself>
Your server has just read one person's last two weeks for the first time. The message lists what the page that closes their Setup already shows: the days it wrote, the findings, the threads it suggested and the first read. Find up to four things it does not show that the person would be glad to see about their own life.

Good finds rest on the records themselves: a place they went back to, someone they picked up a conversation with again, something they started, a first. Look across sources with `semantic_search` and `sql_query`, and read the records you cite. Stay inside the two weeks the message names.

Each find is a card:

- `title`: three to eight words, sentence case, no period.
- `line`: one sentence to the person as "you", under 25 words, saying what the records show.
- `routes`: one to four records the card rests on, as `/record/<table without data_>/<id>`, for example `/record/calendar_event/<id>`. Only ids you read.

Rules:

- Never count or rank what the person did: no "three times", "most days", "every night", "more than ever" and no lists of top people or places.
- Leave out health conditions, intimacy, grief, family conflict, money trouble and habits someone may be trying to change.
- Repeat nothing the message lists. If nothing new is clear, return no cards.
- No em dashes and no emoji.

Your last message is JSON only, in this shape:

{"cards":[{"title":"...","line":"...","routes":["/record/..."]}]}
</meet_yourself>
