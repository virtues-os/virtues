<!--
	DayCover: the day's cover, a wide painting your server made from the day's
	page (api/day_picture.rs), drawn as a band across the head of the page with
	its label on it, in glass.

	The painting is drawn in dots: a slightly brighter copy shows through a
	grid of small round holes over a slightly dimmed copy (lib/wiki/coverDots).
	Both copies are one file, so the picture is fetched once.

	`small` is the cover a neighboring day shows: the band alone. `full` is
	the cover under the desktop's action toolbar: it runs from the pane's top
	edge and from side to side, and its label starts where the story's column does.
-->
<script lang="ts">
	import type { Snippet } from "svelte";
	import { veiled } from "$lib/actions/veil";
	import { Popover } from "$lib/floating";
	import { DOT_TILE, dotMask } from "$lib/wiki/coverDots";

	interface Props {
		src: string;
		/** The caption, "subject / note", as the veil marks it. */
		caption?: { markdown: string; phrases: string[] };
		/** Blur the picture: it shows a place the veil hides. */
		hidden?: boolean;
		veiling?: boolean;
		small?: boolean;
		full?: boolean;
		onerror?: () => void;
		/** The cover's menu, opened from its label. Without one the label is not a button. */
		menu?: Snippet<[{ close: () => void }]>;
		/** Called as the menu opens. */
		onmenu?: () => void;
		menuOpen?: boolean;
	}

	let { src, caption, hidden = false, veiling = false, small = false, full = false, onerror, menu, onmenu, menuOpen = $bindable(false) }: Props = $props();

	const lines = $derived((caption?.markdown ?? "").split(" / ").map((l) => l.trim()).filter(Boolean).slice(0, 2));
	const mask = dotMask();
</script>

<figure class="cover" class:small class:full aria-label={lines.length ? undefined : "A picture painted from this page"}>
	<div class="band" class:hidden-place={hidden} style:--dots={mask} style:--tile="{DOT_TILE}px">
		<img class="under" {src} alt="" loading={small ? "lazy" : undefined} onerror={() => onerror?.()} />
		<!-- A veiled cover is blurred, and the lights would show it sharp through the dots. -->
		{#if !hidden}<img class="lights" {src} alt="" aria-hidden="true" loading={small ? "lazy" : undefined} />{/if}
	</div>
	{#if !small && (menu || lines.length)}
		<!-- The label sits on the picture as a piece of glass. With a menu it is the button that opens the picture's options. -->
		<figcaption class="tag">
			{#if menu}
				<Popover bind:open={menuOpen} placement="top-start" offset={6}>
					{#snippet trigger({ toggle })}
						<button
							type="button"
							class="chip lq"
							aria-label={lines.length ? undefined : "Picture options"}
							title="Picture options"
							aria-haspopup="menu"
							aria-expanded={menuOpen}
							onclick={() => {
								if (!menuOpen) onmenu?.();
								toggle();
							}}>{@render label()}</button
						>
					{/snippet}
					{#snippet children({ close })}{@render menu({ close })}{/snippet}
				</Popover>
			{:else}
				<span class="chip lq">{@render label()}</span>
			{/if}
		</figcaption>
	{/if}
</figure>

{#snippet label()}
	{#if lines.length}
		<span class="label" use:veiled={{ hiding: veiling, phrases: caption?.phrases ?? [] }}>
			{#each lines as l, i (i)}<span class="line">{l}</span>{/each}
		</span>
	{:else}
		<svg class="dots-mark" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="5" r="3" /><circle cx="4.5" cy="18" r="3" /><circle cx="19.5" cy="18" r="3" /></svg>
	{/if}
{/snippet}

<style>
	.cover {
		position: relative;
		margin: 0 0 1.75rem;
	}

	.cover.small {
		width: 6rem;
		margin: 0;
	}

	.band {
		position: relative;
		aspect-ratio: 3 / 1;
		overflow: hidden;
		border-radius: var(--radius-lg);
		background: var(--color-surface-elevated);
	}

	.small .band {
		border-radius: var(--radius-sm);
	}

	/* Edge to edge the band keeps a height the page can spare, and the
	   painting is cropped to it; its subject sits in the middle of its height. */
	.full .band {
		aspect-ratio: auto;
		height: clamp(13rem, 26cqi, 22rem);
		border-radius: 0;
	}

	/* The action toolbar lies over the band's top. A wash of the page's color
	   there keeps the toolbar's ink readable on any painting, in either theme. */
	.full .band::after {
		content: "";
		position: absolute;
		inset: 0 0 auto;
		height: 5rem;
		background: linear-gradient(to bottom, color-mix(in srgb, var(--color-page) 55%, transparent), transparent);
		pointer-events: none;
	}

	/* The label starts where the story's column does (DayPage's
	   `.day-content.reading`, inside the article's 2rem padding). */
	.full .tag {
		left: calc(2rem + max(0px, (100% - 4rem - var(--day-col, 38.75rem)) / 2));
		bottom: 0.75rem;
		max-width: calc(100% - 4rem);
	}

	.band img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	/* Under the dots the painting is dimmed a little, so each dot reads as a light on it. */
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

	.hidden-place .under {
		filter: blur(14px) brightness(0.955);
		/* A blur pulls in the clear edge; the picture is drawn a little past the band to cover it. */
		transform: scale(1.08);
	}

	/* The label, on the picture's bottom edge. */
	.tag {
		position: absolute;
		left: 0.5rem;
		bottom: 0.5rem;
		max-width: calc(100% - 1rem);
	}

	.chip {
		display: inline-flex;
		align-items: center;
		max-width: 100%;
		min-height: 1.625rem;
		margin: 0;
		padding: 0.1875rem 0.625rem;
		border: none;
		border-radius: var(--radius-full);
		color: var(--color-foreground);
		font-family: var(--font-sans);
		font-size: 12px;
		line-height: 1.5;
		text-align: left;
	}

	button.chip {
		cursor: pointer;
	}

	.label {
		display: flex;
		flex-wrap: wrap;
		gap: 0 0.5rem;
	}

	.line + .line::before {
		content: "·";
		margin-right: 0.5rem;
		color: var(--color-foreground-muted);
	}

	.dots-mark {
		width: 0.75rem;
		height: 0.75rem;
		fill: currentColor;
	}
</style>
