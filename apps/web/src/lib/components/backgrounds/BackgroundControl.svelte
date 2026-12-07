<script lang="ts">
	/**
	 * The glass label in the bottom right corner of home, which names the
	 * picture behind it (on the phone, the chat's ⋯ menu instead), and the
	 * popover it opens: the picture with arrows to the one before and
	 * after, the collections of the current style as a grid, and the theme
	 * as one segmented row. Settings › Appearance has the full
	 * picker (agents/plan/backgrounds-plan.md, "The home control").
	 */
	import Icon from '$lib/components/Icon.svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import { Popover } from '$lib/floating';
	import { background } from '$lib/stores/background.svelte';
	import { parseSetting } from '$lib/backgrounds/resolve';
	import { current, isRotating, keep, neighbors, step, thumbnail } from '$lib/backgrounds/controls';
	import { fade } from '$lib/utils/transitions';
	import {
		getAvailableThemes,
		getThemeChoice,
		getThemeShortName,
		setTheme,
		type ThemeChoice,
	} from '$lib/utils/theme';
	import { openSetting } from '$lib/settings/focus';
	import { DEFAULT_ASSISTANT_NAME } from '$lib/settings';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import BottomSheet from '$lib/components/mobile/BottomSheet.svelte';


	// On the phone the popover opens from the chat's ⋯ menu, so its state
	// lives in mobileLayout; the corner button is a desktop thing.
	let localOpen = $state(false);
	const isOpen = $derived(mobileLayout.isMobile ? mobileLayout.backgroundOpen : localOpen);
	function setOpen(next: boolean) {
		if (mobileLayout.isMobile) mobileLayout.backgroundOpen = next;
		else localOpen = next;
	}
	// Home goes away as soon as a chat starts. An open popover must not
	// come back by itself the next time home shows.
	$effect(() => () => {
		if (mobileLayout.isMobile) mobileLayout.backgroundOpen = false;
	});

	let theme = $state<ThemeChoice>(getThemeChoice());
	const themes = getAvailableThemes().map((value) => ({ value, label: getThemeShortName(value) }));

	$effect(() => {
		if (!isOpen) return;
		theme = getThemeChoice();
		void background.ensureStyles();
		if (setting.kind === 'site') void background.ensureSites();
	});

	const setting = $derived(parseSetting(background.setting));
	const now = $derived(current());

	// The style the swiper shows: the setting's, or the first installed one
	// while no style is chosen.
	const style = $derived.by(() => {
		const styles = background.allStyles;
		const name = setting.kind === 'path' ? setting.style : styles[0]?.style;
		return styles.find((s) => s.style === name) ?? null;
	});

	const caption = $derived.by(() => {
		if (setting.kind === 'plain') return { title: 'Plain', note: 'No picture' };
		if (setting.kind === 'site') return { title: background.siteName(setting.id) ?? 'Your site', note: 'One of your sites' };
		if (!now) return { title: 'Background', note: 'Loading' };
		if (setting.kind === 'default') return { title: now.title, note: 'Until you choose a background' };
		return { title: now.title, note: now.collectionTitle };
	});

	const canStep = $derived(setting.kind === 'path' && !!now);

	// The pictures either side of today's, loaded while the popover is open so
	// an arrow shows its picture without waiting for the download.
	const preload = $derived(isOpen && canStep ? neighbors() : []);


	function chooseTheme(next: ThemeChoice) {
		theme = next;
		void setTheme(next);
	}
</script>

{#snippet panel()}
		<div class="panel" class:phone={mobileLayout.isMobile} role="dialog" aria-label="Background and appearance">
			<div class="now">
				<div class="caption">
					{#key caption.title}
						<span class="title" in:fade={{ duration: 220 }}>{caption.title}</span>
					{/key}
					<span class="note">
						<span class="collection-name">{caption.note}</span>
						{#if isRotating() && now}
							<span class="sep" aria-hidden="true">·</span>
							<button type="button" class="keep" onclick={() => keep()}>Keep this picture</button>
						{/if}
					</span>
				</div>
				<div class="arrows">
					<button type="button" class="arrow" aria-label="Previous picture" disabled={!canStep} onclick={() => step(-1)}>
						<Icon icon="mynaui:chevron-left" width="16" />
					</button>
					<button type="button" class="arrow" aria-label="Next picture" disabled={!canStep} onclick={() => step(1)}>
						<Icon icon="mynaui:chevron-right" width="16" />
					</button>
				</div>
			</div>

			{#if style}
				<div class="collections" role="radiogroup" aria-label="Collection">
					{#each style.collections as c (c.id)}
						{@const picked = setting.kind === 'path' && setting.style === style.style && setting.collection === c.id}
						<button
							type="button"
							role="radio"
							class="collection"
							class:picked
							aria-checked={picked}
							onclick={() => background.set(`${style.style}/${c.id}`)}
						>
							<span class="thumb">
								<img src={thumbnail(style.style, c.pictures[0])} alt="" loading="lazy" decoding="async" />
							</span>
							<span class="name">{c.title}</span>
						</button>
					{/each}
				</div>
			{/if}

			<div class="themes">
				<Segmented value={theme} options={themes} label="Theme" onchange={chooseTheme} />
			</div>

			<button
				type="button"
				class="all"
				onclick={() => {
					setOpen(false);
					openSetting('background', DEFAULT_ASSISTANT_NAME);
				}}
			>
				All backgrounds
			</button>

			{#each preload as p (p.key)}
				<picture class="preload" aria-hidden="true">
					<source srcset={p.avif} sizes="100vw" type="image/avif" />
					<img src={p.src} alt="" decoding="async" />
				</picture>
			{/each}
		</div>
{/snippet}

{#if mobileLayout.isMobile}
	<!-- On the phone the chat's ⋯ menu opens it, as a bottom sheet. -->
	{#if isOpen}
		<BottomSheet label="Background and appearance" onClose={() => setOpen(false)}>
			{@render panel()}
		</BottomSheet>
	{/if}
{:else}
	<div class="corner">
		<Popover bind:open={() => isOpen, setOpen} placement="top-end" offset={10}>
			{#snippet trigger({ toggle })}
				<button
					type="button"
					class="lq corner-button"
					aria-label={`Background: ${caption.title}. Change the background or theme`}
					aria-expanded={isOpen}
					aria-haspopup="dialog"
					onclick={toggle}
				>
					{caption.title}
				</button>
			{/snippet}
			{#snippet children()}
				{@render panel()}
			{/snippet}
		</Popover>
	</div>
{/if}

<style>
	.corner {
		position: absolute;
		right: 16px;
		bottom: 16px;
		/* Above the composer (10 in ChatView), which its open panel can reach. */
		z-index: 11;
	}


	/* A glass label as tall as the closed sidebar's Settings square across
	   the window, so the two bottom corners sit on one line. It names the
	   picture, brightens under the pointer and sinks under a press. */
	.corner-button {
		display: inline-flex;
		align-items: center;
		max-width: 240px;
		height: calc(var(--rail-w) - 8px);
		padding: 0 14px;
		overflow: hidden;
		border: none;
		border-radius: var(--radius-lg);
		font: inherit;
		font-size: var(--text-small);
		white-space: nowrap;
		text-overflow: ellipsis;
		color: color-mix(in srgb, var(--color-foreground) 84%, transparent);
		cursor: pointer;
		transition:
			color var(--motion-hover-out) var(--ease-premium),
			box-shadow var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-glass);
	}

	.corner-button:hover,
	.corner-button[aria-expanded='true'] {
		color: var(--color-foreground);
		box-shadow: var(--lq-rim), var(--lq-hover-wash), var(--lq-lift); /* design-ok: glass under the pointer */
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	.corner-button:active {
		transform: scale(var(--press-scale));
	}

	@media (prefers-reduced-motion: reduce) {
		.corner-button {
			transition: none;
		}

		.corner-button:active {
			transform: none;
		}
	}

	/* One column with the same 12px between its parts and 16px at its sides. */
	.panel {
		display: flex;
		flex-direction: column;
		gap: 12px;
		width: 336px;
		padding: 12px 0 4px;
	}
	/* In the phone's sheet it takes the sheet's width. */
	.panel.phone {
		width: auto;
	}

	/* Today's picture: its name and collection on the left, the arrows to
	   the one before and after on the right. */
	.now {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 0 10px 0 16px;
	}

	.caption {
		display: grid;
		flex: 1;
		min-width: 0;
		gap: 2px;
	}

	.title {
		overflow: hidden;
		font-size: var(--text-body);
		font-weight: 500;
		color: var(--color-foreground);
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.note {
		display: flex;
		align-items: baseline;
		gap: 6px;
		min-width: 0;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}

	.collection-name {
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.sep {
		color: var(--color-foreground-subtle);
	}

	.keep {
		flex-shrink: 0;
		padding: 0;
		font: inherit;
		color: var(--color-primary);
		background: none;
		border: none;
		cursor: pointer;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.keep:hover {
		opacity: 0.75;
	}

	.arrows {
		display: flex;
		gap: 2px;
	}

	.arrow {
		display: grid;
		place-items: center;
		width: 30px;
		height: 30px;
		border-radius: var(--radius-full);
		color: var(--color-foreground);
		background: none;
		border: none;
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	.arrow:hover:not(:disabled) {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}

	.arrow:active:not(:disabled) {
		background: var(--active-bg);
	}

	.arrow:disabled {
		color: var(--color-foreground-subtle);
		cursor: default;
	}

	/* The collections of the current style, three to a row, all in view;
	   a long list scrolls inside the panel. The picked one carries a ring
	   that stands off the thumbnail. */
	.collections {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 10px 8px;
		max-height: 276px;
		padding: 2px 16px;
		overflow-y: auto;
	}

	.collection {
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 0;
		padding: 0;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
		text-align: center;
		background: none;
		border: none;
		cursor: pointer;
	}

	.thumb {
		display: block;
		padding: 2px;
		border-radius: calc(var(--radius-md) + 3px);
		/* The ring is an outline, as on the theme cards: a hairline, never a shadow. */
		outline: 1.5px solid transparent;
		outline-offset: -1.5px;
		transition: outline-color var(--motion-hover-out) var(--ease-premium);
	}

	.thumb img {
		display: block;
		width: 100%;
		height: 56px;
		object-fit: cover;
		border-radius: var(--radius-md);
		outline: 1px solid var(--color-border-subtle);
		outline-offset: -1px;
	}

	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.collection:hover,
	.collection.picked {
		color: var(--color-foreground);
	}

	.collection:hover:not(.picked) .thumb {
		outline-color: var(--color-border);
	}

	.collection.picked .thumb {
		outline-color: var(--color-primary);
	}

	/* The theme, as the same segmented control Settings uses, filling the row. */
	.themes {
		padding: 0 16px;
	}
	.themes :global(.segmented) {
		display: flex;
		width: 100%;
	}
	.themes :global(.segmented button) {
		flex: 1 1 0;
		padding-inline: 0;
	}

	/* The way to the full picker, under a hairline. */
	.all {
		height: 34px;
		margin: 0 8px;
		padding: 0 8px;
		border: none;
		border-top: 1px solid var(--color-border-subtle);
		border-radius: 0;
		font: inherit;
		font-size: var(--text-small);
		text-align: left;
		color: var(--color-foreground-muted);
		background: none;
		cursor: pointer;
		transition: color var(--motion-hover-out) var(--ease-premium);
	}

	.all:hover {
		color: var(--color-foreground);
	}

	/* Loaded, never shown. */
	.preload {
		display: none;
	}

	@media (prefers-reduced-motion: reduce) {
		.arrow,
		.keep,
		.thumb,
		.all {
			transition: none;
		}
	}
</style>
