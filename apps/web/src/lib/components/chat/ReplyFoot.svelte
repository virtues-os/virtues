<!--
	The row under the newest finished reply. On the left, the next steps the
	assistant offered, as two or three pills with the main one filled; a tap
	sends the pill's words as your next message, as if you had written them.
	On the right, what you can do with the reply itself: copy it, keep it as
	a page, or ask for it again.

	⌘↵ (Ctrl+Enter off a Mac) takes the main step while the box is empty
	(ChatView calls `takeFirst`), and its pill shows the key then.

	Only the newest reply has the row. Your next message moves it down to the
	reply that follows, so an older turn draws nothing here.

	Unframed, like the reply above it (design.md, "Framed and unframed
	blocks"): the pills and the buttons are the only edges.
-->
<script lang="ts">
	import Chip from "$lib/components/Chip.svelte";
	import IconButton from "$lib/components/IconButton.svelte";
	import { copyText } from "$lib/utils/clipboard";
	import { isAppleKeyboard } from "$lib/utils/platform";

	interface Props {
		/** The next steps, the main one first. Empty when the reply offered none. */
		steps?: string[];
		/** The question the steps answer, from a server that still sends one (state/replyFoot.ts). */
		question?: string | null;
		/** The reply as markdown, for Copy. */
		text: string;
		/** Send a step's words; false when the chat could not take them. */
		onStep?: (text: string) => Promise<boolean>;
		/** Keep the reply as a page. Left out where it can't be kept. */
		onSavePage?: () => Promise<void>;
		/** Ask for the reply again. Left out when that would repeat something the reply did. */
		onTryAgain?: () => void;
		/** Whether ⌘↵ takes the main step now, which its pill then shows. */
		keyed?: boolean;
	}
	let { steps = [], question = null, text, onStep, onSavePage, onTryAgain, keyed = false }: Props = $props();

	const key = isAppleKeyboard ? "⌘↵" : "Ctrl ↵";

	let sending = $state(false);
	let copied = $state(false);
	let saving = $state(false);

	async function take(step: string) {
		if (sending || !onStep) return;
		// Held while it sends, so a second tap cannot send twice; let go if
		// the chat could not take it.
		sending = true;
		if (!(await onStep(step))) sending = false;
	}

	/** Take the main step, as pressing its pill does. False when there is none to take now. */
	export function takeFirst(): boolean {
		if (sending || !onStep || steps.length === 0) return false;
		void take(steps[0]);
		return true;
	}

	async function copy() {
		try {
			await copyText(text);
			copied = true;
			setTimeout(() => (copied = false), 1500);
		} catch {
			/* clipboard unavailable */
		}
	}

	async function savePage() {
		if (saving || !onSavePage) return;
		saving = true;
		try {
			await onSavePage();
		} finally {
			saving = false;
		}
	}
</script>

<div class="foot">
	{#if question && steps.length > 0}
		<p class="question">{question}</p>
	{/if}
	<div class="row">
		{#if steps.length > 0}
			<div class="steps" role="group" aria-label="Next steps">
				{#each steps as step, i (i)}
					<Chip variant={i === 0 ? "primary" : "secondary"} disabled={sending} onclick={() => take(step)}>
						{step}{#if i === 0 && keyed}<span class="key" aria-hidden="true">{key}</span>{/if}
					</Chip>
				{/each}
			</div>
		{/if}
		<div class="actions">
			{#if text}
				<IconButton icon={copied ? "mynaui:check" : "mynaui:copy"} label="Copy" onclick={copy} />
			{/if}
			{#if text && onSavePage}
				<IconButton icon="mynaui:file-plus" label="Save as page" disabled={saving} onclick={savePage} />
			{/if}
			{#if onTryAgain}
				<IconButton icon="mynaui:refresh" label="Try again" onclick={onTryAgain} />
			{/if}
		</div>
	</div>
</div>

<style>
	.foot {
		margin-top: 8px;
		font-family: var(--font-sans);
		animation: foot-in var(--motion-enter) var(--ease-premium);
	}
	.question {
		margin: 0 0 8px;
		font-size: var(--text-small);
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 12px;
	}
	.steps {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		min-width: 0;
	}
	/* The key on the filled pill, quieter than its words. A phone has no
	   keys to press. */
	.key {
		margin-left: 8px;
		color: color-mix(in srgb, var(--color-surface) 55%, var(--color-foreground));
	}
	@media (hover: none) {
		.key {
			display: none;
		}
	}
	/* Pushed to the right edge of the column, and to the right of a second
	   line when the pills take the first. */
	.actions {
		display: flex;
		gap: 4px;
		margin-left: auto;
	}

	@keyframes foot-in {
		from {
			opacity: 0;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.foot {
			animation: none;
		}
	}
</style>
