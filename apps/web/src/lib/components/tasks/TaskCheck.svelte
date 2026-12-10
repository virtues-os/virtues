<script lang="ts">
	/**
	 * The round check a to-do wears, wherever it is listed: empty while open,
	 * filled once it is done.
	 *
	 * `glyph` draws it as a sidebar icon is drawn, a 16px ring on the
	 * sidebar's 1.25px line, for a row whose other marks are icons (the
	 * Inbox). It still takes clicks across the 18px it used to fill.
	 *
	 * Finishing a task plays the toggle cue; opening it again is silent.
	 */
	import { playSound } from "$lib/utils/sounds";

	let {
		done,
		label,
		glyph = false,
		onclick,
	}: {
		done: boolean;
		/** What pressing it does, for a screen reader: "Complete Renew passport". */
		label: string;
		glyph?: boolean;
		onclick: () => void;
	} = $props();

	/** Set when a press finishes the task, so only that change animates. */
	let justDone = $state(false);
</script>

<button
	type="button"
	class="check"
	class:checked={done}
	class:settling={done && justDone}
	class:glyph
	role="checkbox"
	aria-checked={done}
	aria-label={label}
	onanimationend={() => (justDone = false)}
	onclick={() => {
		justDone = !done;
		if (justDone) playSound("toggle");
		onclick();
	}}
>
	{#if done}
		<svg viewBox="0 0 16 16" width={glyph ? 10 : 12} height={glyph ? 10 : 12} aria-hidden="true"
			><path
				class="tick"
				pathLength="1"
				d="M4 8.3 6.7 11 12 5.2"
				fill="none"
				stroke="currentColor"
				stroke-width="1.8"
				stroke-linecap="round"
				stroke-linejoin="round"
			/></svg
		>
	{/if}
</button>

<style>
	.check {
		flex-shrink: 0;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 18px;
		height: 18px;
		border-radius: 50%;
		border: 1.5px solid var(--color-foreground-subtle);
		background: transparent;
		color: var(--color-background);
		cursor: pointer;
		transition:
			background-color 120ms ease,
			border-color 120ms ease;
	}
	.check.glyph {
		position: relative;
		width: 16px;
		height: 16px;
		margin: 1px;
		border-width: 1.25px;
		border-color: var(--color-foreground-muted);
	}
	/* The ring is drawn smaller than the box you can press. */
	.check.glyph::after {
		position: absolute;
		inset: -2px;
		content: '';
	}
	.check:hover {
		border-color: var(--color-foreground-muted);
	}
	.check.glyph:hover {
		border-color: var(--color-foreground);
	}
	.check.checked {
		background: var(--color-foreground-muted);
		border-color: var(--color-foreground-muted);
	}
	/* Finishing a task here, and only then: the ring gives a little, then the
	   tick draws itself. A check that is already done appears still. */
	.check.settling {
		animation: settle 260ms var(--ease-premium);
	}
	.check:active {
		transform: scale(var(--press-scale));
	}
	/* Finishing a task: the ring gives a little, then the tick draws itself. */
	.settling .tick {
		stroke-dasharray: 1;
		animation: draw 220ms var(--ease-premium) 60ms backwards;
	}
	@keyframes settle {
		0% {
			transform: scale(0.86);
		}
		60% {
			transform: scale(1.06);
		}
		100% {
			transform: scale(1);
		}
	}
	@keyframes draw {
		from {
			stroke-dashoffset: 1;
		}
		to {
			stroke-dashoffset: 0;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.check {
			transition: none;
		}
		.check.settling,
		.settling .tick {
			animation: none;
		}
	}
	:global(:root[data-reduce-motion]) .check.settling,
	:global(:root[data-reduce-motion]) .settling .tick {
		animation: none;
	}
</style>
