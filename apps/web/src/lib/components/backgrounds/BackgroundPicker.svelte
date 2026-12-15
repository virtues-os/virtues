<script lang="ts">
	/**
	 * Settings › Appearance › Background: a switch of styles with Plain
	 * first, then the chosen style's collections as cards, then one
	 * collection's pictures. Plain holds no tint and the washes, which are a
	 * style of their own in the setting (`WASH_STYLE`). A choice that stops above a picture changes picture each day
	 * (lib/backgrounds/resolve.ts). Each card shows its picture in the
	 * current appearance, as wide as the strip it stands in. Until a choice
	 * is made, home shows Watercolors, changing daily, and the switch shows
	 * that style (`DEFAULT_STYLE`, lib/backgrounds/builtin.ts).
	 *
	 * A style the server does not have yet follows, with its size. Picking
	 * it downloads it to the server, and it becomes the setting once it is
	 * installed (download in lib/backgrounds/controls.ts).
	 *
	 * Under the styles, your skills that have a view: one can fill the space behind a
	 * new chat, and you can click it there.
	 */
	import { onMount } from 'svelte';
	import { background } from '$lib/stores/background.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import { DEFAULT_STYLE, WASH_STYLE } from '$lib/backgrounds/builtin';
	import { radioKeys } from '$lib/actions/radioKeys';
	import { parseSetting, pictureTitle, viewSetting, type Picture, type StyleManifest } from '$lib/backgrounds/resolve';
	import { downloadNote, readStyles, startDownload, thumbnail } from '$lib/backgrounds/controls';

	onMount(() => {
		background.start();
		void background.ensureViews();
		let stopped = false;
		void readStyles(() => stopped);
		return () => (stopped = true);
	});

	const PLAIN = 'plain';

	const setting = $derived(parseSetting(background.setting));
	const styles = $derived(background.allStyles);
	/** The style on screen: the chosen one, or the default while nothing is chosen. The washes are under Plain. */
	const styleId = $derived.by(() => {
		if (setting.kind === 'plain') return PLAIN;
		if (setting.kind === 'default') return DEFAULT_STYLE;
		if (setting.kind !== 'path') return '';
		return setting.style === WASH_STYLE ? PLAIN : setting.style;
	});
	const style = $derived(styles.find((s) => s.style === styleId) ?? null);
	const washes = $derived(styles.find((s) => s.style === WASH_STYLE) ?? null);
	const listed = $derived(background.listed);
	const collection = $derived(
		style && setting.kind === 'path' && setting.collection ? (style.collections.find((c) => c.id === setting.collection) ?? null) : null,
	);

	// Plain stays first (agents/build/backgrounds.md), then the default
	// style, then the rest in the store's order.
	const options = $derived([
		{ value: PLAIN, label: 'Plain' },
		...listed.filter((s) => s.style === DEFAULT_STYLE).map((s) => ({ value: s.style, label: s.title })),
		...listed.filter((s) => s.style !== DEFAULT_STYLE).map((s) => ({ value: s.style, label: s.title })),
	]);

	const thumb = (s: StyleManifest, p: Picture) => thumbnail(s.style, p);

	/** Up to four pictures for a card that stands for many. */
	function mosaic(s: StyleManifest, pictures: Picture[]): string[] {
		return pictures.slice(0, 4).map((p) => thumb(s, p));
	}

	const firsts = (s: StyleManifest) => s.collections.map((c) => c.pictures[0]).filter(Boolean);
</script>

{#snippet card(label: string, picked: boolean, onclick: () => void, images: string[], kind: 'one' | 'many' | 'view' = 'one', note = '', choice = true)}
	<button type="button" role={choice ? 'radio' : undefined} class="card" class:picked aria-checked={choice ? picked : undefined} {onclick}>
		<span class="frame" class:many={kind === 'many'} class:view={kind === 'view'}>
			{#if kind === 'view'}
				<Icon icon="mynaui:grid" width="16" />
			{/if}
			{#each kind === 'many' ? images : images.slice(0, 1) as src (src)}
				<img {src} alt="" loading="lazy" decoding="async" />
			{/each}
		</span>
		<span class="name">{label}</span>
		{#if note}<span class="note">{note}</span>{/if}
	</button>
{/snippet}

<div class="picker">
	<div class="styles">
		<Segmented label="Background style" value={styleId} {options} onchange={(v) => background.set(v)} />
	</div>

	{#if styleId === PLAIN}
		<div class="cards" role="radiogroup" aria-label="Tint" use:radioKeys>
			{@render card('No tint', setting.kind === 'plain', () => background.set(PLAIN), [])}
			{#each washes?.collections ?? [] as c (c.id)}
				{@render card(
					c.title,
					setting.kind === 'path' && setting.style === WASH_STYLE && setting.collection === c.id,
					() => background.set(`${WASH_STYLE}/${c.id}`),
					washes ? [thumb(washes, c.pictures[0])] : [],
				)}
			{/each}
		</div>
	{/if}

	{#if style}
		<div class="cards" role="radiogroup" aria-label="Collection" use:radioKeys>
			{@render card('Each day', setting.kind !== 'path' || !collection, () => background.set(style.style), mosaic(style, firsts(style)), 'many')}
			{#each style.collections as c (c.id)}
				{@render card(c.title, collection?.id === c.id, () => background.set(`${style.style}/${c.id}`), [thumb(style, c.pictures[0])])}
			{/each}
		</div>
	{/if}

	{#if style && collection && collection.pictures.length > 1}
		<h3 class="step">{collection.title}</h3>
		<div class="cards" role="radiogroup" aria-label="Picture" use:radioKeys>
			{@render card(
				'Each day',
				setting.kind === 'path' && !setting.picture,
				() => background.set(`${style.style}/${collection.id}`),
				mosaic(style, collection.pictures),
				'many',
			)}
			{#each collection.pictures as p (p.id)}
				{@render card(
					pictureTitle(p, background.appearance),
					setting.kind === 'path' && setting.picture === p.id,
					() => background.set(`${style.style}/${collection.id}/${p.id}`),
					[thumb(style, p)],
				)}
			{/each}
		</div>
	{/if}

	{#if background.available.length}
		<h3 class="step">More styles</h3>
		<div class="cards">
			{#each background.available as a (a.style)}
				{@const preview = a.preview[background.appearance] ?? a.preview.light}
				{@render card(a.title, false, () => void startDownload(a.style), preview ? [preview] : [], 'one', downloadNote(a), false)}
			{/each}
		</div>
	{/if}

	{#if background.views?.length}
		<h3 class="step">From your skills</h3>
		<div class="cards" role="radiogroup" aria-label="Skill" use:radioKeys>
			{#each background.views as s (s.id)}
				{@render card(s.name, setting.kind === 'view' && setting.id === s.id, () => background.set(viewSetting(s.id)), [], 'view')}
			{/each}
		</div>
	{/if}
</div>

<style>
	.picker {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}

	/* The switch takes the column's width and scrolls sideways when the
	   server has more styles than fit. */
	.styles {
		overflow-x: auto;
		scrollbar-width: none;
	}

	.styles :global(.segmented) {
		display: flex;
		min-width: max-content;
	}

	/* A name stays on one line; a long one widens its option. */
	.styles :global(.segmented button) {
		flex: 1;
		white-space: nowrap;
	}

	.cards {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 16px 12px;
		margin-top: 16px;
	}

	.step {
		margin: 20px 0 0;
		font-family: var(--font-sans);
		font-size: var(--text-label);
		font-weight: inherit;
		color: var(--color-foreground-muted);
	}

	.step + .cards {
		margin-top: 8px;
	}

	.card {
		display: flex;
		flex-direction: column;
		gap: 8px;
		min-width: 0;
		padding: 0;
		color: var(--color-foreground-muted);
		text-align: left;
		background: none;
		border: none;
		cursor: pointer;
	}

	/* As wide as the strip a picture stands in along the bottom of the
	   window, so a card shows what you will see. */
	.frame {
		display: block;
		aspect-ratio: 2 / 1;
		overflow: hidden;
		border-radius: var(--radius-lg);
		background: var(--desk);
		/* The selection is the accent edge, as on the theme swatches. */
		outline: 1px solid var(--color-border);
		outline-offset: -1px;
		transition: outline-color var(--motion-hover-out) var(--ease-premium);
	}

	.frame.view {
		display: grid;
		place-items: center;
		color: var(--color-foreground-subtle);
	}

	.frame.many {
		display: grid;
		grid-template-columns: 1fr 1fr;
		grid-template-rows: 1fr 1fr;
		gap: 1px;
	}

	.frame img {
		display: block;
		width: 100%;
		height: 100%;
		min-height: 0;
		object-fit: cover;
		object-position: 50% 100%;
	}

	.card:hover .frame {
		outline-color: var(--color-foreground-subtle);
		transition-duration: var(--motion-hover-in);
	}

	.card.picked .frame {
		outline: 2px solid var(--color-primary);
		outline-offset: -2px;
	}

	.card.picked {
		color: var(--color-foreground);
	}

	.name {
		overflow: hidden;
		font-size: var(--text-label);
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.note {
		margin-top: -4px;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}

	@media (prefers-reduced-motion: reduce) {
		.frame {
			transition: none;
		}
	}
</style>
