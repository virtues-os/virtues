<script lang="ts" generics="T extends string">
	/**
	 * A row of tabs as plain labels, with one fully rounded fill under the
	 * chosen one. The fill slides to the next choice and takes its width, so
	 * a change reads as one thing moving. For choosing what a list shows:
	 * the Inbox's Now, Later and Done and its kinds, a project's kinds (All,
	 * Tasks, Records, Story) and the Projects page's Active and Archived.
	 * An option may carry an `icon`, which then stands in for the label (the
	 * label stays its accessible name), as the Inbox's views do.
	 *
	 * Left and Right move the choice, as in a tablist. A setting's few
	 * options, held in a track, are `Segmented` instead.
	 *
	 * The fill is measured from the chosen tab, so a count that changes or a
	 * row that wraps moves it too. The first placement lands without sliding.
	 *
	 * `stretch` gives each tab an equal share of the row and the touch
	 * height, as the phone's Skills page has it. `scroll` keeps the row on
	 * one line that scrolls sideways, as the phone's Inbox kinds do, and
	 * brings the chosen tab into view.
	 */
	import Icon from '$lib/components/Icon.svelte';
	import { SNAPPY_STYLE } from '$lib/utils/springEasing';

	let {
		value,
		options,
		label,
		onchange,
		stretch = false,
		scroll = false,
	}: {
		value: T;
		/** `count`, when given, is said after the label: how many the tab holds. */
		options: readonly { value: T; label: string; count?: number; icon?: string }[];
		/** The row's accessible name. */
		label: string;
		onchange: (value: T) => void;
		/** Equal tabs across the whole row, at the touch height. */
		stretch?: boolean;
		/** One line that scrolls sideways instead of wrapping. */
		scroll?: boolean;
	} = $props();

	function onkeydown(e: KeyboardEvent) {
		const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
		if (!step) return;
		e.preventDefault();
		const i = options.findIndex((o) => o.value === value);
		const next = options[(Math.max(i, 0) + step + options.length) % options.length];
		onchange(next.value);
		const row = e.currentTarget as HTMLElement;
		queueMicrotask(() => row.querySelector<HTMLElement>('[aria-selected="true"]')?.focus());
	}

	let row: HTMLDivElement | undefined = $state();
	let fill = $state<{ x: number; y: number; w: number; h: number } | null>(null);
	let sliding = $state(false);

	function measure() {
		const el = row?.querySelector<HTMLElement>('[aria-selected="true"]');
		fill = el ? { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight } : null;
	}

	/** Scrolls a sideways row just far enough to show the chosen tab and
	 *  the row's inset beside it. */
	function reveal() {
		const el = row?.querySelector<HTMLElement>('[aria-selected="true"]');
		if (!scroll || !row || !el) return;
		const inset = parseFloat(getComputedStyle(row).paddingLeft) || 0;
		const left = el.offsetLeft - inset;
		const right = el.offsetLeft + el.offsetWidth + inset - row.clientWidth;
		const behavior = sliding && !matchMedia('(prefers-reduced-motion: reduce)').matches ? 'smooth' : 'auto';
		if (row.scrollLeft > left) row.scrollTo({ left, behavior });
		else if (row.scrollLeft < right) row.scrollTo({ left: right, behavior });
	}

	// A new choice, or a label or count that changed, places the fill again.
	$effect(() => {
		void value;
		void options;
		measure();
		reveal();
	});

	$effect(() => {
		const el = row;
		if (!el) return;
		// A resize (the row wraps, a font arrives) re-measures in place.
		const sized = new ResizeObserver(() => {
			if (!sliding) return measure();
			sliding = false;
			measure();
			requestAnimationFrame(() => (sliding = true));
		});
		sized.observe(el);
		for (const tab of el.querySelectorAll('[role="tab"]')) sized.observe(tab);
		// Only placements after the first one slide.
		const frame = requestAnimationFrame(() => (sliding = true));
		return () => {
			cancelAnimationFrame(frame);
			sized.disconnect();
		};
	});
</script>

<div bind:this={row} class="pill-tabs" class:stretch class:scroll role="tablist" aria-label={label} tabindex="-1" style={SNAPPY_STYLE} {onkeydown}>
	{#if fill}
		<span
			class="fill"
			class:sliding
			aria-hidden="true"
			style:width="{fill.w}px"
			style:height="{fill.h}px"
			style:transform="translate({fill.x}px, {fill.y}px)"
		></span>
	{/if}
	{#each options as o (o.value)}
		<button
			type="button"
			role="tab"
			class="pill"
			class:icon={!!o.icon}
			aria-selected={value === o.value}
			aria-label={o.icon ? o.label : undefined}
			title={o.icon ? o.label : undefined}
			tabindex={value === o.value ? 0 : -1}
			onclick={() => onchange(o.value)}
			>{#if o.icon}<Icon icon={o.icon} width={16} />{:else}{o.label}{/if}{#if o.count !== undefined}<span class="count">{o.count}</span>{/if}</button
		>
	{/each}
</div>

<style>
	.pill-tabs {
		position: relative;
		isolation: isolate;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px;
		min-width: 0;
		outline: none;
	}
	/* The chosen tab's fill, under the labels. */
	.fill {
		position: absolute;
		top: 0;
		left: 0;
		z-index: -1;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		pointer-events: none;
	}
	/* A spring carries it, so it lands with a little weight and turns
	   around cleanly when you pick again before it has settled. */
	.fill.sliding {
		transition:
			transform var(--spring-ms) var(--spring),
			width var(--spring-ms) var(--spring);
	}
	.pill {
		height: 28px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition:
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	/* A label gives under the press, as a key does. */
	.pill:active {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}
	.pill.icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		padding: 0 8px;
	}
	.pill:hover {
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.stretch {
		display: grid;
		grid-auto-flow: column;
		grid-auto-columns: 1fr;
	}
	.stretch .pill {
		height: 36px;
		font-size: var(--text-label);
	}
	/* One line that scrolls sideways. The caller may run the row out to
	   the screen's edges and set --pill-tabs-inset, so the first tab still
	   lines up with the text beside it. */
	.scroll {
		flex-wrap: nowrap;
		overflow-x: auto;
		overscroll-behavior-x: contain;
		padding-inline: var(--pill-tabs-inset, 0px);
		scrollbar-width: none;
	}
	.scroll::-webkit-scrollbar {
		display: none;
	}
	.scroll .pill {
		flex: none;
		white-space: nowrap;
	}
	.count {
		margin-left: 6px;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}
	.pill[aria-selected='true'] {
		color: var(--color-foreground);
	}
	@media (prefers-reduced-motion: reduce) {
		.pill,
		.fill.sliding {
			transition: none;
		}
		.pill:active {
			transform: none;
		}
	}
</style>
