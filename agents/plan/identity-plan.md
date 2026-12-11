# Identity: who is on the other end of a record

**Status: partly built, the rest proposed for the owner's review.** The
creation rule and the owner's merge are in the code. The identifier tables,
undo of a merge and the one-time cleanup are not. Supersedes the "entity
merge" line in [wiki-notes-plan.md](wiki-notes-plan.md). Settled elsewhere:
identity is deterministic or owner-made, never a model's guess.

## The faults this fixes

Seen on a real server on 2026-10-05; the counts are left out. Companies and
automated senders were stored as people, because every unseen email sender
became one. One human was several people, one row per address or number, with
their records split between the rows.

## What is built

- **Creating a person needs two-way contact:** a contact card, a meeting with
  the owner, or mail the owner wrote. A one-way sender gets no person and no
  ref (`entity_resolution/people.rs`).
- **An automated address never becomes a person**
  (`virtues_helpers::handles::is_automated_address`). Gmail's Promotions and
  Updates categories and known relays were not found as signals in the
  resolver.
- **The owner merges two people** (`merge_people` in `api/entities.rs`). The
  page offers "Same as…?" for people who share a number or an address. The
  absorbed row's name becomes an alias and its id is kept, so an old link
  opens the kept page (`merged_into`). The absorbed row is deleted.
- **A phone contact matches on exact normalized values**
  (`skills/ios-ingest/src/contacts.rs`).

## What is left

Steps 1 and 4, and the undo of a merge from step 3, moved to
[subject-cleanup-plan.md](subject-cleanup-plan.md) on 2026-12-08, which
covers places, organizations and objects as well and undoes a merge
without these tables. Step 2 stays here.

1. **One-time cleanup.** Reclassify existing people whose every identifier is
   automated and never written to, with a dry-run count first.
   `reclassify_person_as_organization` works one row at a time.
2. **Identifiers apart from subjects.** One table with a row per
   `(kind, value)`: an email address, a phone number in E.164, a messaging
   handle. It is derived entirely from records and can be rebuilt at any
   time. A second table assigns identifiers to subjects (`wiki_people`,
   `wiki_orgs`) with who made the assignment: `contact`, `owner` or `rule`.
   `wiki_refs` stays as the materialized join, rebuilt for the identifiers a
   change touched. Today a person's identifiers are the `handles` on its row.
3. **What the tables buy.** Undo of a merge becomes a plain update. The
   `handle_owner` CTE in `resolve_message_senders`, which unnests every
   person's handles on every batch, becomes an index lookup.
4. **Merge rules to add.** Automatic only when one contact card lists both
   identifiers. Suggested when two subjects share a normalized name and
   nothing conflicts; the owner confirms. Where that question is asked is not
   designed: the queue once planned for it is archived
   ([narrative-resolution-plan.md](../archive/narrative-resolution-plan.md)). Never from
   a model's judgment and never from a shared first name.

Steps 2 to 4 need a migration each.

## Open

- **One-way senders that matter.** Proposed: the owner can promote them from
  a "seen, not a contact" list.
- **Group conversations.** Proposed: co-participants do not count as two-way
  contact.
- **Merchants.** Proposed: transactions point at a merchant identifier with
  no subject until the owner cares.
