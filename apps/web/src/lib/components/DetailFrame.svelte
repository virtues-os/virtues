<script lang="ts">
	/**
	 * The frame of a page with a side column: a project's, a task's or an
	 * insight's page. It holds a `<main>` and an `<aside>`, at the same wide
	 * measure and gutters as the list they open from (Page's `full` width), so
	 * the left edge does not move when you open a row. The side column is one
	 * width everywhere, and where the page is narrow (a phone, or one side of
	 * a split window) it goes under the main column.
	 *
	 * You can change the width from the page bar (stores/pageWidth.svelte.ts).
	 * At Reading the side column goes under the main column too, since a
	 * 280px column beside a reading measure leaves the text too narrow.
	 *
	 * `single` is a page with no side column (a project's), at the medium
	 * width unless the page bar says otherwise: its rows carry a title with a
	 * date or actions at the right, which the reading measure squeezes.
	 * `measure` is a page's own narrow width, which a single page then opens
	 * at in place of medium (a project with no goal). `flush` takes the space
	 * off the top, for a page that puts a cover above the frame.
	 */
	import type { Snippet } from 'svelte';
	import { usePageWidth } from '$lib/stores/pageWidth.svelte';

	let {
		children,
		single = false,
		flush = false,
		measure,
	}: { children: Snippet; single?: boolean; flush?: boolean; measure?: string } = $props();

	// svelte-ignore state_referenced_locally
	const width = usePageWidth(() => (single ? (measure ? 'reading' : 'medium') : 'full'), { reading: measure });
</script>

<div class="detail-box">
	<div class="detail-frame" class:stacked={single || width.width === 'reading'} class:flush style:--frame-width={width.css}>
		{@render children()}
	</div>
</div>

<style>
	/* The frame stacks by the width it is given, which in a split window is
	   half the screen's. */
	.detail-box {
		container-type: inline-size;
	}
	.detail-frame {
		position: relative;
		display: grid;
		grid-template-columns: minmax(0, 1fr) 280px;
		gap: 64px;
		/* The width is the text's, as on every other page; the gutters go on top. */
		--frame-gutter: 48px;
		max-width: calc(var(--frame-width) + 2 * var(--frame-gutter));
		margin: 0 auto;
		padding: 48px var(--frame-gutter) 96px;
		transition: max-width var(--motion-hover-out, var(--motion-hover-out)) var(--ease-premium, ease-out);
	}
	.detail-frame > :global(main) {
		min-width: 0;
	}
	.detail-frame.stacked {
		grid-template-columns: minmax(0, 1fr);
		gap: 40px;
	}
	@container (max-width: 900px) {
		.detail-frame {
			grid-template-columns: minmax(0, 1fr);
			gap: 40px;
			--frame-gutter: 20px;
			padding: 40px var(--frame-gutter) 64px;
		}
	}
	/* After the narrow rule, so it wins there too. */
	.detail-frame.flush {
		padding-top: 0;
	}
	@media (prefers-reduced-motion: reduce) {
		.detail-frame {
			transition: none;
		}
	}
</style>
