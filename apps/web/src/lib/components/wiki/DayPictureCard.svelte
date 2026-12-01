<!--
	DayPictureCard: the day's picture as a small card of paper. Your server
	paints one subject and cuts it out of its white (api/day_picture.rs), and
	this card is the paper it sits on: the stock you chose, the subject with a
	soft shadow under it, a typewriter label (the caption's two lines and the
	date), and a small ∴ in the corner.

	The stock is yours, the same on every day (`ui_preferences.day_card`),
	neutral until you choose. Under Dark the card is dark paper whatever the
	stock. "None" draws no card at all: the picture and its label are printed
	straight onto the page. A picture painted before the cut-out still has its own ground, so
	it is multiplied into the paper and faded out at its edges.

	`small` is the card a neighboring day shows: the picture and the date.
-->
<script lang="ts" module>
	export type CardStock = "neutral" | "warm" | "dots" | "lines" | "none";
	export const CARD_STOCKS: { value: CardStock; label: string }[] = [
		{ value: "neutral", label: "Neutral" },
		{ value: "warm", label: "Warm" },
		{ value: "dots", label: "Dots" },
		{ value: "lines", label: "Lines" },
		{ value: "none", label: "None" },
	];
	/** The stock a saved preference names, neutral when it names none. */
	export function cardStock(saved: unknown): CardStock {
		return CARD_STOCKS.some((s) => s.value === saved) ? (saved as CardStock) : "neutral";
	}
</script>

<script lang="ts">
	import type { Snippet } from "svelte";
	import { veiled } from "$lib/actions/veil";
	import { Popover } from "$lib/floating";

	interface Props {
		src: string;
		/** The caption, "subject / note", as the veil marks it. */
		caption: { markdown: string; phrases: string[] };
		/** The page's day, `YYYY-MM-DD`. */
		date: string;
		stock: CardStock;
		/** The subject is cut out of its white (`ground: clear` on the figure). */
		clear?: boolean;
		/** Painted in washes or drawn in line, with edges that fade: it sits in the paper, with no shadow. */
		soft?: boolean;
		/** Blur the picture: it shows a place the veil hides. */
		hidden?: boolean;
		veiling?: boolean;
		small?: boolean;
		onerror?: () => void;
		/** The card's menu, opened from its ∴ mark. Without one the mark is only drawn. */
		menu?: Snippet<[{ close: () => void }]>;
		/** Called as the menu opens. */
		onmenu?: () => void;
		menuOpen?: boolean;
	}

	let { src, caption, date, stock, clear = false, soft = false, hidden = false, veiling = false, small = false, onerror, menu, onmenu, menuOpen = $bindable(false) }: Props = $props();

	const lines = $derived(caption.markdown.split(" / ").map((l) => l.trim()).filter(Boolean).slice(0, 2));
	const stamp = $derived.by(() => {
		const [y, m, d] = date.split("-");
		return `${m}.${d}.${y.slice(2)}`;
	});
</script>

{#snippet glyph()}<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="5" r="3" /><circle cx="4.5" cy="18" r="3" /><circle cx="19.5" cy="18" r="3" /></svg>{/snippet}

<figure class="card {stock}" class:small class:clear class:soft aria-label={lines.length ? undefined : "A picture painted from this page"}>
	<!-- The paper and the picture are clipped to the card; the mark's menu is not. -->
	<div class="paper">
		<span class="ground" aria-hidden="true"></span>
		<img {src} alt="" class:hidden-place={hidden} loading={small ? "lazy" : undefined} onerror={() => onerror?.()} />
	</div>
	{#if !small}
		{#if menu}
			<div class="mark">
				<Popover bind:open={menuOpen} placement="bottom-end" offset={6}>
					{#snippet trigger({ toggle })}
						<button
							type="button"
							class="mark-button"
							aria-label="Picture options"
							title="Picture options"
							aria-haspopup="menu"
							aria-expanded={menuOpen}
							onclick={() => {
								if (!menuOpen) onmenu?.();
								toggle();
							}}>{@render glyph()}</button
						>
					{/snippet}
					{#snippet children({ close })}{@render menu({ close })}{/snippet}
				</Popover>
			</div>
		{:else}
			<span class="mark" aria-hidden="true">{@render glyph()}</span>
		{/if}
	{/if}
	<figcaption class="label">
		{#if !small && lines.length}
			<span class="words" use:veiled={{ hiding: veiling, phrases: caption.phrases }}>{#each lines as l, i (i)}<span class="line">{l}</span>{/each}</span>
		{/if}
		<span class="date">{stamp}</span>
	</figcaption>
</figure>

<style>
	.card {
		--paper: #f6f5f1;
		--ink: #474a52;
		position: relative;
		width: 11.5rem;
		aspect-ratio: 3 / 4;
		margin: 0;
		/* design-ok: a card of paper has a small cut corner, not the app's radius. */
		border-radius: 2px;
		background: var(--paper);
		/* design-ok: the card is a piece of paper on the page, and the subject stands on it; both cast a soft shadow. */
		box-shadow: 0 1px 2px rgba(26, 32, 48, 0.08), 0 10px 24px rgba(26, 32, 48, 0.07);
		color: var(--ink);
	}

	.card.small {
		width: 3.5rem;
		/* design-ok: the card is a piece of paper on the page, and the subject stands on it; both cast a soft shadow. */
		box-shadow: 0 1px 1px rgba(26, 32, 48, 0.08), 0 3px 8px rgba(26, 32, 48, 0.07);
	}

	/* The paper: its color, a fine grain over every stock, and the dots or
	   rules fading out before the label. */
	.ground,
	.ground::before,
	.ground::after {
		position: absolute;
		inset: 0;
		pointer-events: none;
	}

	.ground::after {
		content: "";
		background: url("/day-card/grain.png");
		background-size: 128px;
		mix-blend-mode: multiply;
		opacity: 0.07;
	}

	.warm {
		--paper: #f5f0e6;
	}

	.warm .ground::before {
		content: "";
		background: url("/day-card/paper-warm.jpg") center / cover;
		opacity: 0.35;
		mix-blend-mode: multiply;
	}

	.dots .ground::before,
	.lines .ground::before {
		content: "";
		mask-image: linear-gradient(to bottom, #000 0, #000 62%, transparent 72%);
	}

	.dots .ground::before {
		/* design-ok: the card's paper and its dots or rules are fixed colors, like the painting on it. */
		background: radial-gradient(circle, rgba(71, 74, 82, 0.2) 0.75px, transparent 1.25px) 0 0 / 10px 10px;
	}

	.lines .ground::before {
		/* design-ok: the card's paper and its dots or rules are fixed colors, like the painting on it. */
		background: repeating-linear-gradient(to bottom, transparent 0 13px, rgba(71, 74, 82, 0.11) 13px 14px);
	}

	.small .ground::before {
		display: none;
	}

	/* The subject sits in the upper part of the card, above the label. */
	img {
		position: absolute;
		left: 50%;
		top: 39%;
		width: 88%;
		height: 58%;
		object-fit: contain;
		transform: translate(-50%, -50%);
		mix-blend-mode: multiply;
		mask-image: radial-gradient(ellipse 50% 50% at center, #000 62%, transparent 100%);
	}

	.small img {
		top: 42%;
		width: 88%;
		height: 72%;
	}

	/* A cut-out subject needs no fade: it gets a soft shadow cast down and to
	   the right, as if it stood on the card. */
	.clear img {
		mix-blend-mode: normal;
		mask-image: none;
		/* design-ok: the card is a piece of paper on the page, and the subject stands on it; both cast a soft shadow. */
		filter: drop-shadow(5px 9px 8px rgba(38, 40, 52, 0.2));
	}

	.small.clear img {
		/* design-ok: the card is a piece of paper on the page, and the subject stands on it; both cast a soft shadow. */
		filter: drop-shadow(1px 2px 2px rgba(38, 40, 52, 0.16));
	}

	/* Washes and lines with fading edges are printed into the paper: a shadow
	   under a feathered edge only greys it. */
	.clear.soft img {
		mix-blend-mode: multiply;
		filter: none;
	}

	/* No card: the picture and the label sit on the page itself, with no
	   paper, grain, shadow or tilt. */
	.none {
		aspect-ratio: 1 / 1;
		background: transparent;
		box-shadow: none;
		overflow: visible;
	}

	.none:not(.small) img {
		top: 36%;
		height: 66%;
	}

	.none:not(.small) .label {
		bottom: 0;
	}

	.none:not(.small) .mark {
		bottom: 0.125rem;
	}

	.none .ground {
		display: none;
	}

	.none.clear img {
		mix-blend-mode: multiply;
		filter: none;
	}

	img.hidden-place {
		filter: blur(10px);
	}

	.label {
		position: absolute;
		left: 0.875rem;
		right: 1.75rem;
		bottom: 0.875rem;
		display: flex;
		flex-direction: column;
		gap: 0.1875rem;
		/* design-ok: a typewriter face for the label, as on the paper card the design draws. */
		font-family: "Courier Prime", "Courier New", Courier, var(--font-mono);
		font-size: 0.6875rem;
		line-height: 1.3;
	}

	.words {
		display: flex;
		flex-direction: column;
		gap: 0.1875rem;
	}

	/* A caption written before the label format is one long line: it wraps
	   to two lines and no further. */
	.line {
		display: -webkit-box;
		-webkit-line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.small .label {
		left: 0;
		right: 0;
		bottom: 0.25rem;
		align-items: center;
		font-size: 0.5625rem;
	}

	.paper {
		position: absolute;
		inset: 0;
		overflow: hidden;
		/* design-ok: the paper keeps the card's own cut corner. */
		border-radius: inherit;
	}

	.mark {
		position: absolute;
		right: 0.875rem;
		bottom: 0.9375rem;
		display: flex;
	}

	.mark svg {
		display: block;
		width: 0.625rem;
		height: 0.625rem;
		fill: currentColor;
		opacity: 0.75;
	}

	/* The mark is the card's menu: a little more room to press, and it darkens under the pointer. */
	.mark-button {
		display: flex;
		margin: -0.375rem;
		padding: 0.375rem;
		border: none;
		border-radius: var(--radius-full);
		background: none;
		color: inherit;
		cursor: pointer;
	}

	.mark-button:hover svg,
	.mark-button[aria-expanded="true"] svg {
		opacity: 1;
	}

	/* Dark paper under Dark, whatever the stock. A painting still on its own
	   ground keeps it with the faded edge, since multiplying would black out
	   the paper. */
	:global([data-theme="asgard"]) .card {
		--paper: #262a33;
		--ink: #d9d6cc;
		/* design-ok: the card is a piece of paper on the page, and the subject stands on it; both cast a soft shadow. */
		box-shadow: 0 1px 2px rgba(0, 0, 0, 0.4), 0 8px 22px rgba(0, 0, 0, 0.3);
	}

	:global([data-theme="asgard"]) .warm .ground::before {
		display: none;
	}

	:global([data-theme="asgard"]) .ground::after {
		mix-blend-mode: screen;
		opacity: 0.05;
	}

	:global([data-theme="asgard"]) .dots .ground::before {
		/* design-ok: the card's paper and its dots or rules are fixed colors, like the painting on it. */
		background-image: radial-gradient(circle, rgba(217, 214, 204, 0.18) 0.75px, transparent 1.25px);
	}

	:global([data-theme="asgard"]) .lines .ground::before {
		/* design-ok: the card's paper and its dots or rules are fixed colors, like the painting on it. */
		background-image: repeating-linear-gradient(to bottom, transparent 0 13px, rgba(217, 214, 204, 0.1) 13px 14px);
	}

	:global([data-theme="asgard"]) .none {
		box-shadow: none;
	}

	:global([data-theme="asgard"]) .none.clear img,
	:global([data-theme="asgard"]) .clear.soft img {
		mix-blend-mode: normal;
		filter: none;
	}

	:global([data-theme="asgard"]) .card:not(.clear) img {
		mix-blend-mode: normal;
	}

	:global([data-theme="asgard"]) .clear img {
		/* design-ok: the card is a piece of paper on the page, and the subject stands on it; both cast a soft shadow. */
		filter: drop-shadow(4px 8px 8px rgba(0, 0, 0, 0.45));
	}
</style>
