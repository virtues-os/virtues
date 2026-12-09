<script lang="ts" module>
	/**
	 * The voice mark: seven loosely placed dots, the same object live mode's
	 * cloud grows from (the design's "The voice mark", r 1.1 to 2.2 in an
	 * 18 pt box). Each dot carries its offset from the center, so a hover on
	 * the button around it can spread them.
	 */
	export const MARK_DOTS = [
		{ cx: 9.6, cy: 9.8, r: 2.2 },
		{ cx: 4.4, cy: 8.4, r: 1.8 },
		{ cx: 8.6, cy: 4.4, r: 1.5 },
		{ cx: 13.8, cy: 6.8, r: 1.4 },
		{ cx: 13.4, cy: 13.0, r: 1.7 },
		{ cx: 6.6, cy: 14.0, r: 1.4 },
		{ cx: 2.2, cy: 12.8, r: 1.1 },
	] as const;
</script>

<script lang="ts">
	let { size = 18 }: { size?: number } = $props();
</script>

<svg class="voice-mark" width={size} height={size} viewBox="0 0 18 18" aria-hidden="true">
	{#each MARK_DOTS as dot (dot.cx)}
		<circle
			cx={dot.cx}
			cy={dot.cy}
			r={dot.r}
			style:--dx="{((dot.cx - 9) * 0.15).toFixed(2)}px"
			style:--dy="{((dot.cy - 9) * 0.15).toFixed(2)}px"
		/>
	{/each}
</svg>

<style>
	.voice-mark {
		display: block;
		overflow: visible;
	}
	circle {
		fill: currentColor;
		transition: transform var(--motion-hover-out) var(--ease-premium);
	}
	/* The button around the mark spreads its dots 15% on hover. */
	:global(:hover) > .voice-mark circle {
		transform: translate(var(--dx), var(--dy));
		transition-duration: var(--motion-hover-in);
	}

	@media (prefers-reduced-motion: reduce) {
		circle {
			transition: none;
		}
	}
</style>
