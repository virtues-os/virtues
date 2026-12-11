<!--
	CoverImage: a cover picture drawn in dots, as every cover in the app is
	(a page's, a project's, a day's, the cover picker's choices). The website's
	homepage picture is drawn the same way.

	A slightly brighter copy of the picture shows through a grid of small
	round holes (lib/wiki/coverDots) over a slightly dimmed copy, so each dot
	is a light on the picture and the picture still shows between them. Both
	copies are one file, so the picture is fetched once.

	It fills the box it is put in (absolutely positioned, inset 0); the parent
	sets the size, the corners and `position: relative`. `blurred` hides what
	the picture shows: the lights are left out, since they would show it sharp
	through the dots.
-->
<script module lang="ts">
	import { DOT_TILE, dotMask } from "$lib/wiki/coverDots";

	/** One mask for every cover, built once. */
	const MASK = dotMask();
</script>

<script lang="ts">
	interface Props {
		src: string;
		/** Describes the picture; empty when it is decoration. */
		alt?: string;
		blurred?: boolean;
		/** Load it only when it nears the screen. */
		lazy?: boolean;
		onload?: () => void;
		onerror?: () => void;
	}

	let { src, alt = "", blurred = false, lazy = false, onload, onerror }: Props = $props();
</script>

<span class="cover-image" class:blurred style:--dots={MASK} style:--tile="{DOT_TILE}px">
	<img class="under" {src} {alt} loading={lazy ? "lazy" : undefined} decoding="async" onload={() => onload?.()} onerror={() => onerror?.()} />
	{#if !blurred}<img class="lights" {src} alt="" aria-hidden="true" loading={lazy ? "lazy" : undefined} decoding="async" />{/if}
</span>

<style>
	.cover-image {
		position: absolute;
		inset: 0;
		display: block;
		overflow: hidden;
		/* design-ok: takes the corners its parent sets, which are on the scale. */
		border-radius: inherit;
	}

	img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	/* Under the dots the picture is dimmed a little, so each dot reads as a light on it. */
	.under {
		filter: brightness(0.955);
	}

	.lights {
		filter: brightness(1.09);
		mask-image: var(--dots);
		mask-size: var(--tile) var(--tile);
		mask-repeat: repeat;
		pointer-events: none;
	}

	.blurred .under {
		filter: blur(14px) brightness(0.955);
		/* A blur pulls in the clear edge; the picture is drawn a little past the box to cover it. */
		transform: scale(1.08);
	}
</style>
