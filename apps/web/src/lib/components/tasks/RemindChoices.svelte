<script lang="ts">
	/**
	 * When a task set for later comes back: a field for a typed day or time,
	 * and the usual times under it. The Inbox's Later popover and the task
	 * page's Later menu both draw this. A typed time is read the way the due
	 * date field reads one ("fri 9am", "tomorrow", "5pm", "7p"), and becomes
	 * the first choice as you type; Return takes it. Until then text that is
	 * not a time is only "Not a time yet". Text the reader cannot read can be
	 * sent to your server to read (`TimeAsk`): Return asks, the row shows
	 * what it read, and Return again takes it.
	 *
	 * `onPreview` hears the time the pointer or the typing is on, so the row
	 * can show it before you pick. `numbered` (the popover was opened from
	 * the keyboard) lets 1 to 4 pick a choice while the field is empty.
	 */
	import { onMount } from 'svelte';
	import { readDue } from '$lib/tasks/due';
	import { TimeAsk } from '$lib/tasks/askTime.svelte';
	import { readReminder, reminderFor, remindChoices, remindClock, remindDay } from '$lib/tasks/reminders';

	let {
		onPick,
		onPreview,
		numbered = false,
		now = new Date(),
	}: { onPick: (when: Date) => void; onPreview?: (when: Date | null) => void; numbered?: boolean; now?: Date } = $props();

	const choices = $derived(remindChoices(now));
	/** The choice the pointer is on. */
	let pointed = $state<Date | null>(null);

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
		if (when) return { says: remindDay(when, now), act: () => onPick(when) };
		if (known || asked.is === 'read') return { says: 'That time has passed', act: null };
		if (asked.is === 'asking') return { says: 'Your server is reading it…', act: null };
		if (asked.is === 'unread') return { says: "Your server couldn't read that as a day or a time", act: null };
		if (asked.is === 'failed') return { says: "Your server couldn't read that. Try again", act: () => void ask.ask(text) };
		if (ask.canAsk) return { says: 'Ask your server to read it', act: () => void ask.ask(text) };
		return { says: 'Not a time yet', act: null };
	});

	// What the row shows before you pick: the time you point at, else the one you typed.
	$effect(() => onPreview?.(pointed ?? when));
	$effect(() => () => onPreview?.(null));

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
			const n = numbered && !text ? Number(e.key) : NaN;
			if (n >= 1 && n <= choices.length) {
				e.preventDefault();
				onPick(choices[n - 1].when);
				return;
			}
			if (e.key !== 'Enter' || !row.act) return;
			e.preventDefault();
			row.act();
		}}
	/>
	{#if text.trim()}
		<button type="button" class="opt" class:lead={!!when} disabled={!row.act} onclick={() => row.act?.()}>
			<span>{row.says}</span>
			{#if when}<span class="at">{remindClock(when)}<span class="key">↵</span></span>{/if}
		</button>
		{#if asked.is === 'failed' && asked.why}
			<p class="why">{asked.why}</p>
		{/if}
	{/if}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="choices" onmouseleave={() => (pointed = null)}>
		{#each choices as choice, i (choice.name)}
			<button type="button" class="opt" onclick={() => onPick(choice.when)} onmouseenter={() => (pointed = choice.when)}>
				<span>{choice.name}</span>
				<span class="at">{choice.at}{#if numbered && !text}<span class="key">{i + 1}</span>{/if}</span>
			</button>
		{/each}
	</div>
</div>

<style>
	.remind,
	.choices {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.remind {
		min-width: 280px;
	}
	/* What you typed, read as a time: the choice Return takes. */
	.opt.lead {
		background: var(--active-bg);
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
		display: inline-flex;
		align-items: center;
		gap: 10px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.key {
		min-width: 8px;
		text-align: right;
		color: var(--color-foreground-subtle);
	}
	@media (prefers-reduced-motion: reduce) {
		.opt {
			transition: none;
		}
	}
</style>
