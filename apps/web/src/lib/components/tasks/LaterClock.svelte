<script lang="ts">
	/**
	 * The clock that stands for Later. It is drawn here, not taken from the
	 * icon set, so that its minute hand can turn once when you set a task for
	 * later (`sweep`). Under reduced motion the hand stays still.
	 */
	let { size = 16, sweep = false }: { size?: number; sweep?: boolean } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
	<circle cx="12" cy="12" r="9" />
	<path d="M12 12l3 2" />
	<g class="hand" class:sweep><path d="M12 12V7" /></g>
</svg>

<style>
	svg {
		flex: none;
		display: block;
	}
	.hand {
		transform-box: view-box;
		transform-origin: 12px 12px;
	}
	.hand.sweep {
		animation: later-sweep 350ms var(--ease-premium);
	}
	@keyframes later-sweep {
		from {
			transform: rotate(0deg);
		}
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.hand.sweep {
			animation: none;
		}
	}
</style>
