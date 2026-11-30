<script lang="ts">
	/**
	 * When to be reminded of a task: a field for a typed day or time, and the
	 * usual times under it. The Inbox's reminder bar and the task page's
	 * reminder menu both draw this. A typed time is read the way the due
	 * date field reads one ("fri 9am", "tomorrow", "5pm", "7p"), and Return
	 * takes it. A time that has passed says so. Text the reader cannot read
	 * can be sent to your server to read (`TimeAsk`): Return asks, the row
	 * shows what it read, and Return again takes it.
	 */
	import { onMount } from 'svelte';
	import { readDue } from '$lib/tasks/due';
	import { TimeAsk } from '$lib/tasks/askTime.svelte';
	import { readReminder, reminderFor, remindChoices, remindLabel } from '$lib/tasks/reminders';

	let { onPick, now = new Date() }: { onPick: (when: Date) => void; now?: Date } = $props();

	let text = $state('');
	let field = $state<HTMLInputElement | null>(null);
	const typed = $derived(text.trim() ? readReminder(text, now) : null);
	/** The reader knows the text, so one it gives no moment for has gone by. */
	const known = $derived(!!readDue(text, now));

	const ask = new TimeAsk();
	const asked = $derived(ask.for(text));
	/** The moment in play: the reader's, or the one your server read. */
	const when = $derived(typed ?? (asked.is === 'read' ? reminderFor(asked.read, now) : null));

	/** The row under the field: what it says, and what pressing it or Return does. */
	const row = $derived.by((): { says: string; act: (() => void) | null } => {
		if (when) return { says: 'Bring it back then', act: () => onPick(when) };
		if (known || asked.is === 'read') return { says: 'That time has passed', act: null };
		if (asked.is === 'asking') return { says: 'Your server is reading it…', act: null };
		if (asked.is === 'unread') return { says: "Your server couldn't read that as a day or a time", act: null };
		if (asked.is === 'failed') return { says: "Your server couldn't read that. Try again", act: () => void ask.ask(text) };
		if (ask.canAsk) return { says: 'Ask your server to read it', act: () => void ask.ask(text) };
		return { says: "That isn't a day or a time", act: null };
	});

	onMount(() => field?.focus({ preventScroll: true }));
</script>

<div class="remind">
	<input
		bind:this={field}
		bind:value={text}
		type="text"
		aria-label="When it comes back"
		placeholder="Type a day or a time, like fri 9am"
		onkeydown={(e) => {
			if (e.key !== 'Enter' || !row.act) return;
			e.preventDefault();
			row.act();
		}}
	/>
	{#if text.trim()}
		<button type="button" class="opt" disabled={!row.act} onclick={() => row.act?.()}>
			<span>{row.says}</span>
			{#if when}<span class="at">{remindLabel(when, now)}</span>{/if}
		</button>
		{#if asked.is === 'failed' && asked.why}
			<p class="why">{asked.why}</p>
		{/if}
	{/if}
	{#each remindChoices(now) as choice (choice.name)}
		<button type="button" class="opt" onclick={() => onPick(choice.when)}>
			<span>{choice.name}</span>
			<span class="at">{choice.at}</span>
		</button>
	{/each}
</div>

<style>
	.remind {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 280px;
	}
	input {
		height: 34px;
		margin-bottom: 4px;
		padding: 0 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: var(--color-surface);
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	input::placeholder {
		color: var(--color-foreground-subtle);
	}
	.opt {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		min-height: 34px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		font-size: var(--text-label);
		text-align: left;
		color: var(--color-foreground);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.opt:hover:not(:disabled) {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.why {
		margin: 0;
		padding: 0 12px 4px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.opt:disabled {
		color: var(--color-foreground-subtle);
		cursor: default;
	}
	.at {
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	@media (prefers-reduced-motion: reduce) {
		.opt {
			transition: none;
		}
	}
</style>
