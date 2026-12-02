# Visual direction plan

Status: partly built and partly superseded. The shell, the tokens, home's
headline, notes line and tiles are built, and
[build/design.md](../build/design.md) is the description of them and of what
was removed. The picks listed under "Open decisions" are still open. None is
decided until the owner says so.

On 2026-11-13 the owner locked a visual direction after a long run of design
sketches. The system and one clickable prototype are on the "Final" page of
the Glass explorations canvas in Claude Design
(https://claude.ai/artifact/ESUoWtiDTBP2mTTLTLtPrn).

## What the owner decided

- **2026-11-13, the locked system.** Today's app layout with the Oxford
  tokens. EB Garamond for titles, replies and page text, never bold or
  italic, and Avenir for the interface. Glass is only for controls that float
  over the desk or over content, never behind reading text. One scene, in
  full color on home.
- **2026-11-13, the rail (decision 1).** Closing the sidebar narrows it to
  its glyphs. It opens only by click, with the header toggle (⌘B). No hover
  open and no edge peek. Built.
- **2026-11-13, the ∴ is the sidebar toggle (decision 2).** Built
  (`HeaderMark`). The status capsule decided the same day for the top-right
  corner was later removed: beside the ∴ it read as a second mark. The corner
  now has Search, Sources and Settings.
- **2026-11-13, chat has no print.** The newest reply lands at the message
  box, so a print there would sit under text.
- **2026-11-15, the panes sit inset on the desk** as one rounded sheet, 10px
  from the window's right and bottom edges.
- **2026-11-15, each page keeps its bar under its tab** (decision 3), after a
  one-row header was tried and turned down. On 2026-11-16: a chat's bar names
  the project it is filed in, or nothing.

## What the code has now

- **Home is the empty state of a new chat** (decision 4), with the day as a
  headline (decision 7), in `tabs/views/ChatView.svelte`.
- **The notes line** (decision 5): `chat/home/HomeNotes.svelte` shows one
  note at a time, from what needs you, what the server noticed about your
  tasks and projects, and unread replies. Suggested prompts are removed.
- **Home tiles** (decision 6): `chat/home/HomeTiles.svelte` draws the chat
  you were last in and last night's sleep against the rest of the week. The
  first-pin tile is not found in the code.
- **Paintings** (decision 8) became [backgrounds-plan.md](backgrounds-plan.md).
- **Themes** (decisions 10 and 11): two are left, Oxford for Light and Asgard
  for Dark. Fourteen others were removed on 2026-11-17.
- **A cited passage is lit once** when you arrive at it (`lib/utils/lit.ts`).
- **The ink print in page headers** (decision 9) is not found in the code. An
  ink print of the painting as the desk was tried and removed on 2026-11-15.

## Open decisions

Each has a pick. The numbers are the original ones.

12. **How precisely citations point.** Marking a passage needs anchors in the
    page document ([document-contract-plan.md](document-contract-plan.md)).
    Pick: block-level anchors first, marking the whole block; sentence-level
    later.
13. **Add to page.** Not found in the code. Pick: append a block under the
    page's Notes heading, or at the end when there is none, with a link back
    to the chat and undo.
14. **The chat editing pages.** Pick: edits to the page open beside the chat
    apply with a visible change and undo; edits to any other page ask first.
15. **What tells you your server's state** now that the capsule is gone:
    offline, a reply being written, and something that needs you. The earlier
    pick was to add activity and telemetry events, filtered to work the
    person would care about now.
16. **Serif replies.** Pick: EB Garamond at 19.5px for assistant replies,
    through the shared stylesheet in
    [prose-consolidation-plan.md](prose-consolidation-plan.md).
17. **Mobile.** The phone layout needs its own sketch round before any slice
    that changes the shell.

## Who this is for

The narrative seeker gets the notes line, serif replies and pages the chat
keeps up to date. The quantified self gets one numeric tile on home, and
charts and date cards in replies. The tech prosumer gets a split view where
the chat and the page work on each other. For someone in recovery, nothing on
home counts, ranks or warns, and any note can be set aside. For the data
sovereign, nothing here marks where work runs; that is in the manual and
[privacy-boundary.md](../build/privacy-boundary.md).

## When this plan is done

Delete it when decisions 12 to 17 are settled or moved to the plans that own
them. What stays is [build/design.md](../build/design.md).
