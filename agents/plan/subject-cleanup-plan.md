# Subject cleanup: one row for each person, place, organization and object

**Status: decided 2026-12-08, nothing built.** The owner asked for it on
2026-12-08 ("Plan the cleanup") and answered its decisions the same day.
It takes over steps 1 and 4 of [identity-plan.md](identity-plan.md) and the
undo of a merge, which that plan had left to its identifier tables. Those
tables stay there. Naming places stays in
[place-questions-plan.md](place-questions-plan.md). Who a name in a
conversation means stays in
[name-resolution-plan.md](name-resolution-plan.md).

## Why this comes before articles

The wiki's subjects are created by rules (`entity_resolution/`), and the
rules leave four kinds of mess behind. A note on an article cannot fix any
of them, because each one is a fault in which rows exist.

- **One person is several rows.** A contact card, an email address someone
  wrote from and a calendar attendee each made a row before the others
  existed. Their records are split between the rows, so no page shows the
  whole person.
- **A business is a person.** A sender stored before the two-way contact
  rule, or a contact card someone saved for a shop, sits among the people.
  The per-conversation read then links a conversation about the business to
  a "person".
- **A row is you.** A second card with your full name is a namesake to the
  code, so the per-conversation read can link a package notice addressed to
  you to that card. `Subjects::without_your_name` removes only your first
  name from the candidates.
- **Rows nothing points at.** A phone's address book import makes a person
  for every card, including people who never appear in a single record.
  They fill the People list and would count in any ranking.

Places and organizations have smaller versions of the same faults: an
unnamed place a few meters from a named one, and one business under two
merchant spellings.

Duplicates also break name resolution. A shared first name is scored by
the ties each holder has to the people in a conversation (`about::choose`),
and two rows for one person split those ties, so neither row leads and no
link is made. Ranking subjects for a first article has the same fault: a
person split across three rows ranks as three smaller people.

## What each persona gets

- **Narrative seeker:** one page per person, with every conversation on it,
  so an article about them can be written at all.
- **Quantified self:** counts on a person's page that add up, because the
  records are no longer split.
- **Tech prosumer:** a People list that looks like their life instead of
  their address book.
- **Recovery:** questions arrive in the Inbox a few at a time, an
  unanswered one leaves by itself, and nothing asks twice. The review page
  shows how many pairs are left only when you open it.
- **Data sovereign:** the rule stages run on the server with no model. The
  Lite filter's row in [privacy-boundary.md](../build/privacy-boundary.md)
  lists exactly what it sends, and every merge your server made is listed
  on the kept page with Undo.

## What the code has today

| Kind | Created by | Merge | Change kind | Delete |
|---|---|---|---|---|
| Person | contact cards, two-way email, calendar attendees (`entity_resolution/people.rs`) | you, from "Same as…?" on the page (`entities::merge_people`), offered only for a shared number or address (`people_sharing_a_handle`) | you, to an organization (`reclassify_person_as_organization`) | you |
| Place | stays from location (`entity_resolution/places.rs`), named by you | none. Overlapping stays merge, places do not | none | you |
| Organization | transaction merchants (`resolve_or_create_merchant_org`), and reclassified people | none | none | you |
| Object | you | none | none | you |

`merge_people` moves refs, notes, rules, chat edit grants, pins, project
items, the main link of a project and the article, keeps the absorbed name
as an alias, and records the absorbed id in `metadata.merged_from` so an old
link still opens the kept page (`merged_into`). The absorbed row is deleted,
so a merge cannot be undone yet. Aliases are rows in `wiki_aliases` with a
scope (`with_person_id`) and a source (`made_by`: `you`, `contacts`,
`answer` or `earlier`).

## The design

The cleanup is one nightly step in the `entity-resolution` skill, after
linking, run only on the skill's cron trigger (04:30), so the runs that
follow each ingest stay as fast as they are today. It has four stages.

### Stage 1: code finds candidate pairs

Each kind has its own keys. A pair is a candidate when the key matches.

- **People.** The same name after normalizing case, spacing and
  punctuation. One row's name is the first word of the other's ("Theo" and
  "Theo Marsh") and the two share a conversation or a calendar event. A
  shared number or address, which `people_sharing_a_handle` finds today.
- **People that are businesses.** Every address the row holds is automated
  (`is_automated_address`) and you never wrote to it. Or its name matches
  an organization's after normalizing, and it has no phone number.
- **Rows that are you.** A row holding one of your addresses or numbers
  (`owner_addresses`), or a row with your full name.
- **Places.** One place's center inside the other's radius (`radius_m`),
  when at most one is named or both have the same name. The stay
  detector's `SAME_STAY_METERS` is too wide for this: two shops on one
  block are inside it.
- **Organizations.** The same name after the merchant normalization
  (`normalize_merchant_name`), case and a trailing "Inc", "LLC" or ".com". A name
  that only starts with another's is not a match: two products of one
  company are different subjects.

Before anything else, stage 1 drops every pair or row the cleanup's
memory says to leave alone (below). That check is code, so a pair you
answered is never offered to Lite or to you again.

### Stage 2: rules settle the certain pairs

These need no question. Each runs with a dry run first that counts what it
would change, and the counts go to the person running it, not into a file.

- **One contact card listed both identifiers.** The two rows are one card
  that was split. Merge. This is identity-plan's rule for automatic
  merges.
- **A row holding your address or number.** Merge it into you.
- **A person that is a business** by the automated-address test. Reclassify
  as an organization (`reclassify_person_as_organization`, which keeps the
  emails and phones in `metadata`).
- **An unnamed place whose center is inside a named place's radius.**
  Merge the unnamed one into the named one.
- **Two organizations with the same normalized name.** Merge.

A rule merge writes the absorbed name as an alias with a new source,
`rule`, so the alias editor can show where it came from.

### Stage 3: Lite decides which pairs are worth a question

Every pair the rules did not settle is a question in the worst case, and
most of them are a first name that two unrelated people share with a third
row. Lite reads each new pair in batches of 25 and answers one of three
ways: ask, don't ask, or unsure (which counts as ask). It never merges
(owner, 2026-12-08: "Lite filters which pairs become questions. Yes.").

Its "don't ask" is kept in the `entity-resolution` skill's state
(`app_skills.state`, where the skill already keeps `messages_seen`), keyed
by the pair and a fingerprint of the evidence Lite was shown. A pair is
judged once, and again only when its evidence moves, for example when the
two start sharing conversations. Without that, every night would pay to
judge the same pairs again. It is not stored with your decisions below:
it is the model's, and it expires.

It is sent the two names, what made each row (a contact card, an email
address, a calendar invite), the email domains each holds, how many
conversations each appears in, whether they share any, and the titles of
up to three conversations each. It is not sent a number or an address.

### Stage 4: the question in the Inbox

A new suggestion kind, `same`, in `app_suggestions`, beside `task`, `who`
and `description`. It reads "Are Theo and Theo Marsh the same person?" with
a line of evidence for each ("in 12 conversations with you", "from your
contacts") and three answers:

- **Same person** merges them. The kept row is the one from a contact
  card, or else the one with more refs.
- **Different people** writes the pair to `wiki_subject_merges` as
  `not_same`, and the pair is never offered again.
- **Not now** sets it aside like any Inbox item.

A pair withdraws itself when you merge or delete either row by hand.

### How many questions, and how to answer more

Questions are not stored ahead of time. The candidates are worked out
again each night, which is cheap, and only the ones shown become Inbox
items. So the waiting list is the set of pairs still undecided, and it
shrinks as you answer; nothing piles up in the Inbox.

- **Three new `same` questions a day** (owner, 2026-12-08: "Three sounds
  right"), the pairs with the most evidence first: shared conversations,
  then shared calendar events, then a shared email domain.
- **At most six open at once.** A day with six still open adds none.
- **An unanswered question leaves after 14 days.** Its pair goes back to
  the pool behind pairs never shown, and is not remembered as an answer.
  An Inbox that holds old questions is the pressure the recovery persona
  asks us to leave out.
- **More when you want them.** The owner asked "what if a person wants to
  do more?". The People, Places and Organizations lists get a filter,
  "Possible duplicates", that lists every undecided pair with the same
  three answers. It is where the count of pairs left is shown. The Inbox
  card links to it ("See more like this"). Answering there needs no daily
  limit, because you chose to be there.

When the Inbox backlog with a shown-per-day limit is built
([name-resolution-plan.md](name-resolution-plan.md) records the owner
asking for it), the three-a-day rule becomes that limit's setting for this
kind.

## What `wiki_subject_merges` remembers

The owner, 2026-12-08: "a certain memory would be needed too, even on the
pre-pass deterministic side. Like 'user said that these are not the same,
stop the candidate pairs from suggesting them again and again'." He named
the table: `wiki_subject_merges`.

CRMs and master data tools call this pass match and merge. They keep a
"not a match" list beside the merge history so a rejected pair is not
suggested again, and an unmerge that reverses a merge. Here both are one
table, one row per decision about which subject rows are one thing:

| column | what it holds |
|---|---|
| `entity_type` | person, place, organization or object: the kind of `a_id` |
| `a_id`, `b_id` | the pair, in a fixed order. For a reclassify, `a_id` is the person and `b_id` the organization made from it. `b_id` is null only for `stays_person` |
| `outcome` | `merged`, `not_same`, `reclassified` (a person turned into an organization) or `stays_person` (this person is not a business) |
| `kept_id` | for `merged`: which of the two survived |
| `made_by` | `you`, `rule` or `answer` (you answered a `same` question) |
| `moved` | for `merged` and `reclassified`: what moved, so it can be undone (below) |
| `created_at`, `undone_at` | when it was decided, and when a merge or reclassify was undone |

"This row is not you" is a `not_same` pair with your own person row.

The rules for it:

- **Stage 1 reads it before anything else.** A pair with any row here, and
  a person marked `stays_person`, is dropped, so neither the rules, Lite
  nor the Inbox sees it.
- **Your decisions never expire.** Only you can change one, from the
  subject page ("You said Theo and Theo Marsh are different people.
  Change").
- **Undo turns a merge into a refusal.** Undoing a merge sets `undone_at`
  and adds a `not_same` row for the pair. Undoing a reclassify adds
  `stays_person`. The history stays.
- **A merged-away id keeps its rows.** A decision about a row that was
  later merged follows it to the kept row, as refs do.

This is the same shape as `wiki_ref_removals`, which stops the
per-conversation read from linking a conversation you unlinked, applied to
the rows themselves.

### Rows nothing points at

A person with no refs, no aliases you made, no page edits and no project
links is hidden from the People list and from article ranking, and stays in
the table. Hidden is a query (`NOT EXISTS` over those four), so nothing is
stored that could go stale. The person comes back the first time a record
points at them.

## One merge for every kind, and its undo

Merging places, organizations and objects needs what `merge_people`
already does for people: move refs, notes, rules, pins, project items,
project main links, articles and aliases, and record `merged_from`. That
becomes one function, `api::subject_merge::merge(kind, keep, absorb,
made_by)`, with the person-only steps (phones, emails, handles, birthday,
bond) in a branch for people. `merge_people` and its route move onto it in
the same change, and each subject page gets "Same as…?".

The owner, 2026-12-08: "lets plan undo too in this." So no merge deletes
anything any more. Every merge, yours, a rule's or an answer's, can be
undone.

### What a merge keeps

- **The absorbed row stays**, with a new column `merged_into_id` set. Every
  list, search, ranking and the per-conversation read leave out rows with
  it set. `merged_into` reads the column instead of searching
  `metadata.merged_from`.
- **A `merged` row in `wiki_subject_merges`** records what moved in
  `moved`, a JSON record of the ref ids moved, the ref ids
  dropped as duplicates of the kept row's, the aliases added, the
  addresses, numbers and handles folded in, and each field of the kept row
  that was empty and was filled from the absorbed row.
- **An article.** If both rows had one, the absorbed row keeps its own
  (hidden with it) instead of having it deleted.

### What undo does

One transaction, from the `merged` row:

1. Moves the recorded refs back, and restores the dropped duplicates.
2. Removes the aliases the merge added, and the addresses, numbers and
   handles it folded in.
3. Empties the fields it filled, unless you edited them since.
4. Clears `merged_into_id`, and moves the article back if it moved.
5. Sets `undone_at` and adds a `not_same` row, so the pair is not offered
   again.

Two things arrive after a merge that the record cannot list. Refs made by
entity resolution since the merge, from the absorbed row's addresses and
numbers, are re-pointed by running the sender and recipient passes for
those handles once. Links the per-conversation read made to the kept row
since the merge stay where they are, each with its reason and Remove.

Undo is offered on the kept page, in a line under the name: "Merged with
Theo Marsh by your server on 4 March. Undo." A merge you made says "by
you". A reclassify is undone the same way, from the organization's page.

### Order

Undo ships with the one merge (slice 2), before any rule merges by itself.
That answers the old question of whether rules may merge before a merge
can be undone: they may not, and they do not need to wait for the
identifier tables either.

## Slices

1. **Count on a copy.** Read-only queries on a copy of a real server for
   each stage-1 key and stage-2 rule. The numbers stay in chat. This says
   which rules are worth building first.
2. **One merge and its undo.** `api::subject_merge`,
   `wiki_subject_merges` and `merged_into_id` (migration), `merge_people`
   and `reclassify_person_as_organization` moved onto it, "Same as…?" and
   the Undo line on every subject page.
3. **Refusals.** `not_same` and `stays_person` written by undo and by
   "Different people", and the line on a subject page that lets you change
   one.
4. **The rules.** Stage 1 and stage 2 in `entity-resolution`, each rule
   with its dry run, and alias source `rule` (migration).
5. **Hidden rows.** The People list and the ranking leave them out.
6. **The question.** Suggestion kind `same`, the Inbox card and its three
   answers, three a day, six open, 14 days, and the "Possible duplicates"
   filter.
7. **The Lite filter.** The prompt, an eval of invented pairs in
   `virtues-core/tests/fixtures/`, "don't ask" in the skill's state with
   its evidence fingerprint, the privacy row and the manual's paragraph.

## Decisions

Answered by the owner on 2026-12-08:

1. **Lite filters which pairs become questions.** "Yes." This narrows
   identity-plan's rule that identity is never a model's guess: the model
   picks which questions to ask, and only you or a rule merge.
2. **Rules merge only once a merge can be undone.** "lets plan undo too in
   this." Undo is slice 2, before the rules.
3. **Rows nothing points at are hidden, not deleted.** "Hide them; don't
   delete them."
4. **Three questions a day, a bounded backlog, and a way to do more.**
   "Three sounds right, but the backlog shouldnt grow unbounded imo, right?
   And what if a person wants to do more?" Answered above: questions are
   not stored ahead, six open at most, 14 days, and the "Possible
   duplicates" filter. The six and the 14 days are the designer's numbers,
   not confirmed.
5. **A second card with your full name.** Left to the designer ("i trust
   your judgement here"). A row that holds one of your addresses or numbers
   is you and is merged by rule. A row that only shares your full name is
   asked about once, because a person with your name who emails you is
   possible, and a wrong merge into you would put a stranger's messages on
   your own page. "Not me" is kept as a `not_same` pair with your row.

Decided alongside, for the wiki: one `wiki-maintainer` skill keeps every
wiki article current, subjects and project stories alike (owner,
2026-12-08: "yes, one wiki-maintainer skill, used for all subjects and
projects"). That work is planned apart from this one.

## Not in this plan

- **Which subjects get a first article.** That is the wiki maintainer's
  ranking. This plan makes the counts it ranks on correct.
- **About-links from one-way business email.** That belongs to the
  per-conversation read (`semantic-resolution`). It decides which
  conversations link to subjects and does not change which rows exist.
- **Brands you only talk about.** They stay organizations. Whether one
  needs an article is the ranking's question.
