<script lang="ts">
	/**
	 * The panel glyph on the controls that hide and show a panel: the
	 * sidebar (WindowHeader's Hide, the main header's Show) on the left edge,
	 * and the side pane (the main header's toggle) on the right. It is
	 * AtlasIcon's `sidebar` drawing split in two, so its divider can move on
	 * its own: under the pointer the divider slides the way the panel is
	 * about to go.
	 */
	import { SHELL_GLYPH_PX } from '$lib/components/sidebar/AtlasIcon.svelte';

	let { dir, edge = 'left' }: { dir: 'hide' | 'show'; edge?: 'left' | 'right' } = $props();

	/** 1.25px of ink on the 24-unit box, as AtlasIcon draws. */
	const STROKE = (1.25 * 24) / SHELL_GLYPH_PX;
</script>

<svg
	class="panel-glyph {dir} {edge}"
	width={SHELL_GLYPH_PX}
	height={SHELL_GLYPH_PX}
	viewBox="0 0 24 24"
	aria-hidden="true"
	focusable="false"
>
	<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width={STROKE}>
		<path d="M3 9.4c0-2.24 0-3.36.436-4.216a4 4 0 0 1 1.748-1.748C6.04 3 7.16 3 9.4 3h5.2c2.24 0 3.36 0 4.216.436a4 4 0 0 1 1.748 1.748C21 6.04 21 7.16 21 9.4v5.2c0 2.24 0 3.36-.436 4.216a4 4 0 0 1-1.748 1.748C17.96 21 16.84 21 14.6 21H9.4c-2.24 0-3.36 0-4.216-.436a4 4 0 0 1-1.748-1.748C3 17.96 3 16.84 3 14.6z" />
		<path class="divider" d={edge === 'left' ? 'M9 3.5v17' : 'M15 3.5v17'} />
	</g>
</svg>

<style>
	.panel-glyph {
		display: block;
		flex: none;
	}

	.divider {
		transition: transform var(--motion-hover-out) var(--ease-premium);
	}

	:global(button:hover) .left.hide .divider,
	:global(button:hover) .right.show .divider {
		transform: translateX(-3px);
		transition-duration: var(--motion-state);
	}

	:global(button:hover) .left.show .divider,
	:global(button:hover) .right.hide .divider {
		transform: translateX(3px);
		transition-duration: var(--motion-state);
	}

	@media (prefers-reduced-motion: reduce) {
		.divider {
			transition: none;
		}
	}
</style>
