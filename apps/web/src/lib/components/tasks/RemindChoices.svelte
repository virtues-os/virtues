<script lang="ts">
	/**
	 * When to be reminded of a task: a field for a typed day or time, and the
	 * usual times under it. The Inbox's reminder bar and the task page's
	 * reminder menu both draw this. A typed time is read the way the due
	 * date field reads one ("fri 9am", "tomorrow", "5pm"), and Return takes
	 * it.
	 */
	import { onMount } from 'svelte';
	import { readReminder, remindChoices, remindLabel } from '$lib/tasks/reminders';

	let { onPick, now = new Date() }: { onPick: (when: Date) => void; now?: Date } = $props();

	let text = $state('');
	let field = $state<HTMLInputElement | null>(null);
	const typed = $derived(text.trim() ? readReminder(text, now) : null);

	onMount(() => field?.focus({ preventScroll: true }));
</script>

<div class="remind">
	<input
		bind:this={field}
		bind:value={text}
		type="text"
		aria-label="When to remind you"
		placeholder="Type a day or a time, like fri 9am"
		onkeydown={(e) => {
			if (e.key !== 'Enter' || !typed) return;
			e.preventDefault();
			onPick(typed);
		}}
	/>
	{#if text.trim()}
		<button type="button" class="opt" disabled={!typed} onclick={() => typed && onPick(typed)}>
			<span>{typed ? 'Remind me then' : "That isn't a time still to come"}</span>
			{#if typed}<span class="at">{remindLabel(typed, now)}</span>{/if}
		</button>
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
