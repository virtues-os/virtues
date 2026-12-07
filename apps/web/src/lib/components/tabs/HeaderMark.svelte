<script lang="ts">
	/**
	 * The left end of the window header, over the sidebar. It has one job
	 * in each state.
	 *
	 * Open, it is the sidebar's first row: the ∴ on the column the rows'
	 * icons stand on, and your assistant's name where their labels start. It
	 * opens the server menu (serverMenu.ts). The icons at the
	 * row's end search and hide the sidebar (WindowHeader).
	 *
	 * Closed, it is the top of the rail and shows the sidebar glyph, the
	 * same icon that hid the sidebar, and shows the sidebar again (⌘B). The
	 * server menu waits for the open sidebar. The rail has no Settings row;
	 * ⌘, opens Settings from anywhere.
	 *
	 * In the Mac app, where the window's buttons take the start of the row,
	 * the open sidebar shows the ∴ alone as a square before the row's icons,
	 * opening the same menu. Closed, the sidebar glyph stands beside the
	 * buttons on its own glass.
	 *
	 * The window header places it and gives it its width. The app's opening
	 * scales the dots (`.header-mark .mark-dot`, routes/(app)/+layout.svelte).
	 */
	import { sidebarState, SIDEBAR_INSET } from '$lib/stores/sidebarState.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import { onMount } from 'svelte';
	import PanelGlyph from './PanelGlyph.svelte';
	import { assistantName } from '$lib/stores/assistantName.svelte';
	import { serverMenuItems } from './serverMenu';

	let {
		width,
		standalone = false,
		named = true,
		menu = false,
	}: {
		width: number;
		standalone?: boolean;
		named?: boolean;
		/** Opens the server menu (serverMenu.ts) instead of showing the
		 *  sidebar. True while the sidebar is open. */
		menu?: boolean;
	} = $props();

	const open = $derived(!sidebarState.collapsed);
	/** Laid out as a row (∴ then the name) only when it shows the name. */
	const asRow = $derived(open && named);
	/** A sidebar row's own inset (HomePanel `.panel-row`), so the ∴ stands on
	 *  the column of the rows' icons and the name on the column of their labels. */
	const ROW_INSET = 8;

	const name = $derived(assistantName.name);
	onMount(() => void assistantName.load());

	/** How far a sidebar row stands in from the glass's edge (UnifiedSidebar). */
	const GLASS_INSET = 4;

	let menuOpen = $state(false);
	$effect(() => {
		if (!contextMenu.visible) menuOpen = false;
	});
	// The sidebar's list steps back while the menu is up, as it does behind
	// the New menu (HomePanel).
	$effect(() => {
		sidebarState.headMenuOpen = menuOpen;
		return () => (sidebarState.headMenuOpen = false);
	});

	async function openMenu(el: HTMLElement) {
		if (menuOpen) {
			contextMenu.hide();
			return;
		}
		const items = await serverMenuItems();
		const r = el.getBoundingClientRect();
		// As wide as the sidebar's rows and standing where they stand, like
		// the New menu, wherever in the row the ∴ is.
		const left = SIDEBAR_INSET + GLASS_INSET;
		contextMenu.show({ x: left, y: r.bottom }, items, {
			anchor: { x: left, y: r.top, width: sidebarState.width - 2 * GLASS_INSET, height: r.height },
			placement: 'bottom-start',
			fitAnchor: true,
		});
		menuOpen = true;
	}
</script>

<button
	type="button"
	class="header-mark"
	class:standalone
	class:sidebar-shown={asRow}
	class:resizing={sidebarState.resizing}
	class:menu
	class:menu-open={menuOpen}
	style:width="{width}px"
	onclick={(e) => (menu ? void openMenu(e.currentTarget) : sidebarState.toggle())}
	aria-label={menu ? name : open ? 'Hide the sidebar' : 'Show the sidebar'}
	aria-haspopup={menu ? 'menu' : undefined}
	aria-expanded={menu ? menuOpen : open}
	data-tip={asRow || menu ? undefined : open ? 'Hide the sidebar' : 'Show the sidebar'}
	data-tip-key={asRow || menu ? undefined : 'mod+b'}
	style:padding-left="{asRow ? ROW_INSET : (width - 16) / 2}px"
>
	<!-- Its own glass, beside the Mac app's window buttons. It is a layer
	     rather than a class on the button so it can fade while the
	     sidebar's glass rises around the glyph or draws away from it. -->
	<span class="mark-glass lq" aria-hidden="true"></span>
	<span class="mark-slot">
	{#if menu}
		<!-- The dots are drawn, not typed: the app icon's triangle on the
		     24-unit box `virtues:logo` uses in icons.ts, so the header, the
		     chat and the Dock show one mark. It is drawn at 14px in the 16px
		     icon slot, on the same centre as the icon's triangle but 1px
		     tighter (side 13.3, not 15), with 3.5px dots (r 3), set by eye
		     against the outline icons under it. -->
		<svg class="mark" viewBox="0 0 24 24" width="14" height="14" aria-hidden="true" focusable="false">
			<circle class="mark-dot apex" cx="12" cy="6" r="3" />
			<circle class="mark-dot left" cx="5.36" cy="17.5" r="3" />
			<circle class="mark-dot right" cx="18.64" cy="17.5" r="3" />
		</svg>
	{:else}
		<PanelGlyph dir="show" />
	{/if}
	</span>
	{#if named}
		<span class="mark-label" aria-hidden="true">{name}</span>
	{/if}
</button>

<style>
	/* As tall as a tab. Laid out like a sidebar row: the ∴, as large as a
	   row's icon, then the name where a row's label starts. Closed it is as
	   wide as a rail row, with the ∴ in the middle (the inset is set inline
	   from the width). Its width and the inset ease on the sidebar's clock,
	   so the ∴ moves with the icons below it. */
	.header-mark {
		display: flex;
		align-items: center;
		gap: var(--sidebar-interactive-gap);
		height: var(--chrome-tab-h);
		flex: none;
		padding: 0;
		overflow: hidden;
		border: none;
		border-radius: var(--radius-lg);
		/* The sidebar rows' grey, so the solid ∴ weighs no more than the
		   outline icons under it. The pointer brings it up, as it does a row. */
		color: var(--sidebar-ink);
		white-space: nowrap;
		transition:
			width var(--motion-sidebar) var(--ease-sidebar),
			padding-left var(--motion-sidebar) var(--ease-sidebar),
			border-radius var(--motion-sidebar) var(--ease-sidebar),
			background-color var(--motion-hover-out) var(--ease-premium),
			box-shadow var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-glass);
	}

	.header-mark:is(:hover, :focus-visible) {
		color: var(--sidebar-ink-strong);
	}

	.header-mark {
		position: relative;
		background: transparent;
	}

	/* On the sidebar's glass it has no surface of its own. */
	.header-mark:not(.standalone) {
		border-radius: var(--sidebar-interactive-radius);
	}

	/* Standing alone it has its own glass (`.lq`). Opening, the glass goes
	   quickly as the sidebar's glass comes up around the ∴. Closing, it
	   comes back once the sidebar's glass has drawn away. */
	.mark-glass {
		position: absolute;
		inset: 0;
		border-radius: inherit;
		pointer-events: none;
		opacity: 0;
		transition: opacity 120ms var(--ease-premium);
	}

	.standalone .mark-glass {
		opacity: 1;
		transition: opacity 200ms var(--ease-premium) 160ms;
	}

	.standalone:hover .mark-glass {
		box-shadow: var(--lq-rim), var(--lq-hover-wash), var(--lq-lift); /* design-ok: glass under the pointer */
	}

	/* The glint where the pointer is, as on glass buttons (app.css). The
	   root layout keeps --lq-x and --lq-y on this button. */
	.mark-glass::after {
		content: "";
		position: absolute;
		inset: 0;
		border-radius: inherit; /* design-ok: takes its element's radius */
		background: radial-gradient(circle at var(--lq-x, 50%) var(--lq-y, 0%), var(--lq-glint), transparent 65%);
		opacity: 0;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.standalone:hover .mark-glass::after {
		opacity: 1;
		transition-duration: var(--motion-hover-in);
	}

	.mark-slot,
	.mark-label {
		position: relative;
	}

	.header-mark.resizing {
		transition: none;
	}

	/* On the sidebar's glass it lights as a row does, by the glass's own
	   light under the pointer (UnifiedSidebar). Standing alone, its own
	   glass brightens instead (`.mark-glass`). */

	/* The square sinks under a press and springs back. The open row does
	   not: a full-width row that shrank would read as a wobble. */
	.header-mark:not(.sidebar-shown):active {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-sidebar), var(--motion-sidebar), var(--motion-sidebar), var(--motion-hover-in), var(--motion-hover-in), var(--motion-press);
	}

	.mark-slot {
		flex: none;
		width: var(--sidebar-interactive-icon-size);
		height: var(--sidebar-interactive-icon-size);
		display: grid;
		place-items: center;
	}

	/* Your assistant's name, set as a row's label (HomePanel .panel-row). It
	   comes and goes with the sidebar's words
	   (UnifiedSidebar): in after the sidebar is partly open, out before its
	   edge reaches it. */
	.mark-label {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		font-family: var(--font-sans);
		font-size: var(--chrome-label-font-size);
		line-height: 18px;
		opacity: 0;
		transform: translateX(-4px);
		transition:
			opacity 100ms ease-in,
			transform 100ms ease-in;
	}

	/* The open row takes the rows' hover fill under the pointer, coming up
	   fast and going off slow as theirs does, and holds it while its menu
	   is open. The row is as tall as a tab and starts at the glass's top,
	   so a fill on the row itself would touch that edge. The fill is drawn
	   inset to the height of Search and Hide beside it (WindowHeader's
	   `--tool-size`), on their line, and keeps a row's corner. */
	.header-mark:not(.standalone)::before {
		content: "";
		position: absolute;
		inset: calc((var(--chrome-tab-h) - var(--tool-size, 28px)) / 2) 0;
		border-radius: var(--sidebar-interactive-radius);
		background: var(--hover-bg);
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.header-mark:not(.standalone):hover::before,
	.header-mark.menu-open::before {
		opacity: 1;
		transition-duration: var(--motion-hover-in);
	}

	/* At the top of the closed rail the fill is the rail rows' circle
	   (glide's `.round`): as wide as the button and as tall. */
	.header-mark:not(.menu):not(.standalone)::before {
		inset: calc((var(--chrome-tab-h) - var(--sidebar-interactive-height)) / 2) 0;
		border-radius: 50%;
	}

	.sidebar-shown .mark-label {
		opacity: 1;
		transform: none;
		transition:
			opacity 160ms var(--ease-premium),
			transform 160ms var(--ease-premium);
	}

	.mark {
		display: block;
		/* The app opening scales the dots past the 24-box. */
		overflow: visible;
	}

	.mark-dot {
		fill: currentColor;
		transform-box: fill-box;
		transform-origin: center;
	}

	@media (prefers-reduced-motion: reduce) {
		.header-mark,
		.mark-glass,
		.mark-label {
			transition: none !important;
		}

		.header-mark:active {
			transform: none;
		}
	}
</style>
