# Chat UI review, 2026-10-21

This is the short form of a review of the chat UI written on 2026-10-21 against commit 4ceea332c. The review covered the new-chat screen, the composer, the working state (the ∴ mark, the status line, the steps fold), replies and figures, approvals, citations, long chats and phones. It had nine code audits with a second reader on each of 228 findings, six web research sweeps, specs for thirteen areas and an eleven-slice plan. The chat UI changed a great deal afterwards. On 2026-12-01 the findings were checked against the code, and the specs, the plan and every finding that was fixed or could not be confirmed were removed. The full text is in git: `git show 11ab0fdb1:agents/record/chat-ui-review-2026-10-21.md`.

Web paths below are under `apps/web/src/lib/`. Server paths are under `virtues-core/src/`. Line numbers are from 2026-12-01. The ids in brackets are the review's finding ids.

## Owner decisions the review recorded

The review listed these as standing on 2026-10-21. It dates one of them and quotes the owner on two. Text after a colon describes the code on 2026-12-01.

- The serif is never bold: two breaches remain, listed under "Transcript and replies".
- No italic serif.
- No uppercase tracked serif: `components/chat/interview/ChapterLifeline.svelte:490-494` still sets the "now" label this way [start-24].
- "Significance is the model's judgment."
- Never rebuild Home. The review cut the brief's new-chat widgets on this ground: the empty chat has since gained a home scene with two tiles (`components/chat/home/HomeTiles.svelte`).
- "Skills, not modes", so Deep research becomes a skill: built. Deep research and the admin shell are skills (`api/chat_mode.rs:63-76`).
- No hardcoded badge colors and no hardcoded model ids: the files that broke these (`InlineCitation.svelte`, `LocalModelCard.svelte`) are gone.
- A note of 2026-10-06 says to drop Allow for chat-authored applets: the code now asks before every skill action except list and get (`tools/executor.rs:338-357`).
- No new NPU work: the local chat mode is gone.
- No streaks or games for recovery.
- Never lead a day summary with step counts.
- Never tighten a request field.
- The Airlock ceremony stays reverted, and the iMessage reply UI stays cut.
- No feature promises a phone alert while APNs sends nothing.

Two later rules in `CLAUDE.md` replace parts of the review. The persona tiers there answer the review's question about persona order. The rule against marking work as on or off your server removes the review's "Where this ran" proposal and its findings about provenance labels.

## Findings still true on 2026-12-01

### Composer

- Pressing Enter while the capability banner shows erases the message: `handleChatSubmit` returns early and `ChatInput` then clears the field (`components/tabs/views/ChatView.svelte:1851`, `components/ChatInput.svelte:377-391`) [composer-2].
- Window width decides whether Enter sends or breaks the line, so a narrow desktop window gets the phone rule (`document/composer.ts:420`, `stores/mobileLayout.svelte.ts:19-28`) [composer-6].
- No key stops a turn, and the trailing button shows Send in place of Stop while a draft exists (`ChatInput.svelte:198-201`, `composer.ts:442`) [transcript-12, working-14, composer-8].
- A paste over 1,500 characters becomes a file attachment (`composer.ts:41`) [composer-13].
- Attachments travel as base64 inside the message and are sent again on every later turn (`components/chat/state/attachments.svelte.ts:98-106`) [composer-15].
- The composer nests a `role="textbox"` wrapper around the editor's own textbox and uses the fixed id `chat-input` (`ChatInput.svelte:521, 600`) [a11y-17, composer-16].
- Every empty chat focuses the composer, phones included (`ChatView.svelte:1187-1195`) [mobile-4].

### While the assistant works

- A reply with no tool calls or reasoning loses its thinking block when it finishes, so it has no landing and no "Worked for" line (`ChatView.svelte:2250`) [working-1].
- The mark always starts in the three-dot movement, and the block shown before the reply is a separate instance (`components/ThinkingMark.svelte:298`, `ChatView.svelte:2606-2620`) [working-4].
- The status line has no state for writing the reply and says "Thinking" or "Sitting with this one" (`components/ThinkingBlock.svelte:117-134`) [working-5].
- Five dots means 15 seconds have passed or six calls were made (`ThinkingBlock.svelte:146-149`) [working-7, knows-10].
- Under reduced motion the mark draws three dots at every depth (`ThinkingMark.svelte:340-366`) [working-9, motion-11].
- Text the model writes before a tool call streams into the reply, then moves into the fold when the call starts (`components/chat/state/transcript.ts:96-99`) [working-13, transcript-8].
- The wait for automatic compaction shows the ordinary "Thinking" block (`ChatView.svelte:2606-2620`) [start-16].
- The server sums usage and cost per turn and sends neither during the stream (`api/turn_recorder.rs:273-288, 322`) [knows-4].
- The live finish reason folds the step limit, the budget and waiting for you into `other` (`api/turn_recorder.rs:348-352`) [knows-18].

### Approvals

- Deny does nothing, and the card stays live on old turns (`ChatView.svelte:2306-2317`) [reply-ui-4, bug-2].
- Allow sends "Allowed. Run exactly that command." as a message from you (`ChatView.svelte:398-405`) [transcript-16].
- A turn paused for Allow plays the landing animation (`ChatView.svelte:2267-2268`) [working-20].
- The approval card is not announced, and its buttons are named only "Allow" and "Deny" (`components/chat/PageBindingInline.svelte:116-138`) [a11y-5].
- Approval copy names "AI" as the actor (`tools/executor.rs:455`, `PageBindingInline.svelte:55`) [knows-20, copy-23].

### Transcript and replies

- The transcript has no roles, labels or headings; a message carries only `data-role` (`ChatView.svelte:2209`) [a11y-3].
- The transcript shows no send times and no day breaks (`ChatView.svelte`) [transcript-10].
- Code cards, diff cards and message images open only on a click (`components/chat/CodeInterpreterCard.svelte:110`, `EditDiffCard.svelte:98`, `MessageFile.svelte:28-33`) [a11y-6].
- The turn rail takes one tab stop per turn (`components/Rail.svelte:201`) [a11y-13, transcript-13].
- Compaction uses a template written for code handoffs, and the checkpoint card shows the raw summary (`api/compaction.rs:94-123`, `components/chat/CompactionCheckpoint.svelte:74`) [start-7, transcript-22].
- "Reconnect" and "Connect an AI" on the error card link to `/` (`components/chat/ChatError.svelte:260-262`) [start-18].
- h5 and h6 ask for weight 600 in the one-weight serif of articles, which was not checked in a browser (`apps/web/src/themes.css:267-268`, `styles/prose.css:124-138`) [type-2].
- The "Virtues" word on an empty chat carries a 0.2px stroke (`components/chat/NewChatMark.svelte:37`) [start-11].
- The interview and getting-started rooms still branch through `ChatView.svelte`, which names `inRoom` or `inInterview` 31 times [start-22].
- `mod+w` opens the wiki (`components/sidebar/UnifiedSidebar.svelte:144-148`) [ux-16].

### Figures

- A bar or line chart over hours labels every point with the same date (`components/chat/show/show.ts:203-208`) [reply-ui-3].
- Chart values answer only pointer movement, and the chart's label uses raw column keys (`show/ShowChart.svelte:170-173`) [a11y-7, reply-ui-14, mobile-2].
- The timeline wraps its buttons in `role="img"` (`show/ShowTimeline.svelte:94, 113-119`) [a11y-8].
- The phone shell turns pinch zoom off, and a plot from code has no larger view and uses its file name as alt text (`apps/web/src/hooks.client.ts:64`, `components/chat/TurnFigures.svelte:33`) [mobile-3, bug-20].

### What the assistant knows

- The prompt that writes chat titles does not read the owner's "Never bring up" rules (`api/chats.rs:885-975`).
- The context view's Provider row is always "—" (`api/chats.rs:504`) [knows-5].
- The context gauge counts an attached image by the length of its base64 text and uses one remembered prompt size for every chat (`api/token_estimation.rs:68-73, 138-143`) [knows-9, knows-8].
- "Place: at X now" has no age limit on an open visit (`api/circumstances.rs:274-275`) [knows-13].
- A failed read of the narrative identity returns an empty string with no log (`api/chat.rs:849-866`) [knows-14].

## Questions for the owner that are still open

The review asked 42. These still match the code. The numbers are the review's.

- Q1. Should the landing run 960 ms in place of 2,000 ms (`ThinkingMark.svelte:4`)?
- Q2. Keep the status line's shimmer, or leave the mark as the only working signal (`ThinkingBlock.svelte:599`)?
- Q3. Should every reply keep a "Worked for" line, or only replies with tool calls or reasoning, as today?
- Q9. Build "share a figure as an image", or never?
- Q13. Math now renders with KaTeX. Are its italic variables the one exception to "no italic serif", or should they be upright?
- Q17. Should a chart's first series be an ink ramp, or the primary blue as today (`show/ShowChart.svelte:284, 298`)?
- Q23. Should the interview and getting-started rooms leave `ChatView.svelte`?
- Q29. Allow whole-page pinch zoom in the phone shell?
- Q30. Should context use appear in the composer? Today it appears only in the context view.
- Q41. Should your sent message render as markdown? Today it is plain text because of VIR-333 (`components/UserMessage.svelte:10-13`).
- Q42. Should a long sent message fold at 12 or 16 lines in place of 8 (`UserMessage.svelte:66`)?
