<script lang="ts">
	/**
	 * One placeholder bar for content that has not arrived yet. Lay bones out
	 * in the shape of what they stand in for (a row's cells, a card's lines),
	 * so nothing moves when the real content replaces them.
	 *
	 * A soft highlight passes across the bone, then rests for the last 30% of
	 * the cycle. The pause keeps it quiet behind the page instead of a
	 * constant blur. The pass is a translated pseudo-element, so it runs on
	 * the compositor and keeps moving while the main thread is busy loading.
	 *
	 * Under reduced motion nothing travels: the bone pulses in opacity, so it
	 * still looks like it is waiting.
	 *
	 * Bones are decoration. Put `role="status"` and a label on the group that
	 * holds them, not on each bone.
	 */
	let {
		width = '100%',
		height = '9px',
		radius = 'var(--radius-sm)',
		delay = 0,
		class: className = ''
	}: {
		width?: string;
		height?: string;
		radius?: string;
		/** Milliseconds. Stagger rows a little so the pass reads top to bottom. */
		delay?: number;
		class?: string;
	} = $props();
</script>

<span
	class="bone {className}"
	aria-hidden="true"
	style:width
	style:height
	style:border-radius={radius}
	style:--bone-delay="{delay}ms"
></span>

<style>
	.bone {
		position: relative;
		display: block;
		flex: none;
		overflow: hidden;
		background: color-mix(in oklab, var(--color-foreground) 8%, transparent);
	}

	.bone::after {
		content: '';
		position: absolute;
		inset: 0;
		background: linear-gradient(
			90deg,
			transparent,
			color-mix(in oklab, var(--color-foreground) 8%, transparent),
			transparent
		);
		translate: -100% 0;
		animation: bone-pass 1.6s cubic-bezier(0.45, 0, 0.55, 1) infinite;
		animation-delay: var(--bone-delay, 0ms);
	}

	@keyframes bone-pass {
		70%,
		100% {
			translate: 100% 0;
		}
	}

	@keyframes bone-pulse {
		0%,
		100% {
			opacity: 1;
		}
		50% {
			opacity: 0.4;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.bone {
			animation: bone-pulse 1.6s ease-in-out infinite;
			animation-delay: var(--bone-delay, 0ms);
		}
		.bone::after {
			display: none;
		}
	}

	/* Reduce motion in Settings cuts every animation to one 1ms run, which
	   would leave the pass parked at one edge. Hide it instead. */
	:global(:root[data-reduce-motion]) .bone::after {
		display: none;
	}
</style>
