<script lang="ts">
	/**
	 * The preview in Settings, Appearance: home as the app draws it, small,
	 * with your settings on it. It is laid out at a window's real size and
	 * scaled to fit, so the sidebar, the headline, the composer and the
	 * background keep the proportions they have in the window.
	 *
	 * The headline and the row under the composer are home's own components
	 * (HomeHero, HomeQuickNav). The sidebar and the composer are drawn here
	 * from the same tokens, since the real ones carry your data and a live
	 * editor. As in the window, the sidebar stands flat on the desk and the
	 * picture is in the main card. The whole preview is inert: it is a
	 * picture.
	 *
	 * The names in its sidebar are invented.
	 */
	import Background from '$lib/components/Background.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import AtlasIcon from '$lib/components/sidebar/AtlasIcon.svelte';
	import HomeHero from '$lib/components/chat/home/HomeHero.svelte';
	import HomeQuickNav from '$lib/components/chat/home/HomeQuickNav.svelte';

	let { assistantName }: { assistantName: string } = $props();

	/** The window the preview is laid out as, in CSS pixels before scaling. */
	const WIDTH = 1040;
	const HEIGHT = 660;

	let stageWidth = $state(0);
	const scale = $derived(stageWidth / WIDTH);

	const DOORS = [
		{ label: 'Inbox', glyph: 'inbox' },
		{ label: 'Wiki', glyph: 'wiki' },
		{ label: 'Skills', glyph: 'skills' },
	];

	/** Recent chats and pages for the sidebar. */
	const RECENTS = ['Repainting the porch', 'A reading list for winter'];

	/** Projects for the sidebar, each tile in one of the accent swatches. */
	const PROJECTS = [
		{ label: 'Half marathon', accent: 'teal' },
		{ label: 'Kitchen plan', accent: 'purple' },
		{ label: 'Garden notes', accent: 'pink' },
	];
</script>

<!-- A picture of the app: nothing in it takes the focus or joins the page's outline. -->
<div class="stage" bind:clientWidth={stageWidth} style:height="{HEIGHT * scale}px" inert>
	{#if stageWidth > 0}
		<div class="window" style:width="{WIDTH}px" style:height="{HEIGHT}px" style:transform="scale({scale})">
			<div class="sidebar">
				<div class="top">
					<svg class="mark" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
						<circle cx="8" cy="3.6" r="2" /><circle cx="3.4" cy="12" r="2" /><circle cx="12.6" cy="12" r="2" />
					</svg>
					<span class="name">{assistantName}</span>
					<AtlasIcon name="search" />
					<span class="pressed"><AtlasIcon name="new" /></span>
					<AtlasIcon name="sidebar" />
				</div>
				{#each DOORS as door (door.label)}
					<div class="row"><AtlasIcon name={door.glyph} />{door.label}</div>
				{/each}
				<div class="row head">Recents</div>
				{#each RECENTS as recent (recent)}
					<div class="row">{recent}</div>
				{/each}
				<div class="row head">Projects</div>
				{#each PROJECTS as project (project.label)}
					<div class="row"><span class="tile" data-accent={project.accent}></span>{project.label}</div>
				{/each}
			</div>

			<div class="card">
				<div class="scene" aria-hidden="true"><Background position="70% 100%" /></div>
				<div class="home">
					<HomeHero />
					<div class="composer lq">
						<span class="placeholder">Ask anything, or type @ to add context</span>
						<Icon icon="mynaui:plus" width="18" />
						<span class="mic"><Icon icon="mynaui:microphone" width="17" /></span>
					</div>
					<HomeQuickNav />
				</div>
			</div>
		</div>
	{/if}
</div>

<style>
	.stage {
		position: relative;
		isolation: isolate;
		overflow: hidden;
		border-radius: var(--radius-xl);
		background: var(--desk);
		outline: 1px solid var(--color-border);
		outline-offset: -1px;
	}

	.window {
		position: absolute;
		top: 0;
		left: 0;
		transform-origin: 0 0;
	}

	/* The main card: paper on the desk beside the sidebar, with the
	   picture along its bottom, as a new chat has it (SplitContainer). */
	.card {
		position: absolute;
		top: 12px;
		right: 12px;
		bottom: 12px;
		left: 244px;
		overflow: hidden;
		isolation: isolate;
		background: var(--page);
		border: 1px solid var(--card-edge);
		border-radius: var(--radius-lg);
	}

	.scene {
		--strip-height: 44%;
		--strip-mask: var(--window-scene-mask);
		position: absolute;
		inset: 0;
		z-index: -1;
	}

	/* The open sidebar: flat on the desk, its rows 32px tall and 2px
	   apart, 4px in from its edge with 8px of padding. */
	.sidebar {
		position: absolute;
		top: 10px; /* design-ok: the sidebar's own inset in the window header */
		bottom: 12px;
		left: 12px;
		display: flex;
		flex-direction: column;
		gap: 2px; /* design-ok: the sidebar's rows stand 2px apart */
		width: 224px;
		box-sizing: border-box;
		padding: 6px 4px;
		font-size: var(--text-label);
		color: var(--sidebar-ink);
	}

	.top,
	.row {
		display: flex;
		align-items: center;
		gap: 10px; /* design-ok: the gap between a sidebar row's icon and its label */
		height: 32px;
		padding: 0 8px;
	}

	.top {
		height: 34px;
		margin-bottom: 8px;
	}

	.top .name {
		flex: 1;
	}

	.mark {
		flex: none;
		fill: var(--sidebar-ink);
	}

	.sidebar :global(.atlas-icon) {
		flex: none;
		opacity: var(--sidebar-icon-opacity);
	}

	.row.head {
		margin-top: 8px;
		opacity: 0.72;
	}

	/* A project's tile, tinted 16% in its color. The swatch's own rule gives
	   the color for the theme on screen. */
	.tile {
		flex: none;
		width: 16px;
		height: 16px;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--accent-light) 16%, transparent);
	}

	:global([data-theme='asgard']) .tile {
		background: color-mix(in srgb, var(--accent-dark) 16%, transparent);
	}

	/* New stands for the new chat on screen, so it has the selected tint. */
	.pressed {
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		border-radius: var(--radius-sm);
		background: var(--active-bg);
		color: var(--sidebar-ink-strong);
	}

	.pressed :global(.atlas-icon) {
		opacity: 1;
	}

	/* Home: the headline, the composer and the row under it, in a column
	   centered in the card, a little above the middle. */
	.home {
		position: absolute;
		top: 38%;
		right: 0;
		left: 0;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
	}

	.composer {
		display: flex;
		align-items: center;
		gap: 12px;
		width: min(var(--reading-measure, 42rem), calc(100% - 2 * var(--reading-gutter, 1.5rem)));
		height: 48px;
		box-sizing: border-box;
		padding: 0 8px 0 20px;
		border-radius: 26px; /* design-ok: the composer's own round ends, as ChatInput draws them */
		color: var(--color-foreground-muted);
	}

	.placeholder {
		flex: 1;
		font-size: var(--text-body);
		color: var(--color-foreground-subtle);
	}

	.mic {
		display: grid;
		place-items: center;
		width: 32px;
		height: 32px;
		border-radius: 50%;
		background: var(--fill-bg);
	}
</style>
