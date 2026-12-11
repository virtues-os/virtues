<script lang="ts">
	/**
	 * What to do next with the thing on show, floating at the bottom of its
	 * page: a row of next steps, each one press, over a round field for
	 * saying it in your own words.
	 *
	 * Return sends what you typed. With nothing typed, Return goes to the
	 * next row and the arrows move through the list, so you can stay in the
	 * field and work down the Inbox. Escape leaves the field.
	 */
	import Chip from '$lib/components/Chip.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import LaterClock from '$lib/components/tasks/LaterClock.svelte';
	import { inComposition } from '$lib/utils/ime';

	export interface NextStep {
		label: string;
		/** A Myna icon, or `later` for the clock that stands for Later. */
		icon?: string;
		/** The main answer of its row, filled. At most one. */
		primary?: boolean;
		run: () => void;
	}

	let {
		steps,
		placeholder,
		onSend,
		onStep,
	}: {
		steps: NextStep[];
		placeholder: string;
		onSend: (text: string) => void;
		/** Move through the list: 1 for the next row, -1 for the one before. */
		onStep: (by: number) => void;
	} = $props();

	let text = $state('');
	const ready = $derived(text.trim().length > 0);

	function send() {
		if (!ready) return;
		onSend(text.trim());
		text = '';
	}
</script>

<div class="dock">
	{#if steps.length > 0}
		<div class="steps">
			{#each steps as s (s.label)}
				<Chip variant={s.primary ? 'primary' : 'secondary'} onclick={s.run}>
					{#if s.icon === 'later'}<LaterClock size={14} />{:else if s.icon}<Icon icon={s.icon} width="14" />{/if}{s.label}
				</Chip>
			{/each}
		</div>
	{/if}
	<div class="bar">
		<input
			bind:value={text}
			{placeholder}
			aria-label="Say what to do with this"
			onkeydown={(e) => {
				if (inComposition(e)) return;
				if (e.key === 'Enter') {
					e.preventDefault();
					if (ready) send();
					else onStep(1);
				} else if (!text && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
					e.preventDefault();
					onStep(e.key === 'ArrowDown' ? 1 : -1);
				} else if (e.key === 'Escape') {
					text = '';
					e.currentTarget.blur();
				}
			}}
		/>
		<button type="button" class="send" disabled={!ready} aria-label="Send" onclick={send}>
			<Icon icon="mynaui:arrow-up" width="16" />
		</button>
	</div>
</div>

<style>
	.dock {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	/* The steps stand on the page's surface, so text that scrolls under them stays readable. */
	.steps {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		padding: 0 2px;
	}
	.steps :global(.chip) {
		gap: 6px;
	}
	.steps :global(.chip[data-variant='secondary']) {
		background: var(--color-surface);
		color: var(--color-foreground);
	}
	.steps :global(.chip[data-variant='secondary'] svg) {
		color: var(--color-foreground-muted);
	}
	.steps :global(.chip[data-variant='secondary']:hover:not(:disabled)) {
		background: color-mix(in srgb, var(--color-foreground) 5%, var(--color-surface));
	}
	/* A round field, the same height and edge as the list's add box beside it. */
	.bar {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 44px;
		box-sizing: border-box;
		/* The send button is 32px in a 44px bar: 6px from the edge, all round. */
		padding: 0 6px 0 18px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-full);
		background: var(--color-surface);
		transition: border-color var(--motion-hover-out) var(--ease-premium);
	}
	.bar:hover,
	.bar:focus-within {
		border-color: var(--color-border-strong);
	}
	input {
		flex: 1 1 auto;
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
		outline: none;
	}
	input::placeholder {
		color: var(--color-foreground-subtle);
	}
	.send {
		display: inline-flex;
		flex: none;
		align-items: center;
		justify-content: center;
		width: 32px;
		height: 32px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--color-foreground);
		color: var(--color-surface);
		cursor: pointer;
		transition:
			background-color var(--motion-state) var(--ease-premium),
			color var(--motion-state) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	.send:disabled {
		background: var(--fill-bg);
		color: var(--color-foreground-subtle);
		cursor: default;
	}
	.send:active:not(:disabled) {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}
	@media (prefers-reduced-motion: reduce) {
		.bar,
		.send {
			transition: none;
		}
	}
</style>
