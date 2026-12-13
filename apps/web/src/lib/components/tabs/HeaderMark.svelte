<script lang="ts">
	/**
	 * The start of the sidebar's first row: the ∴ on the column the rows'
	 * icons stand on, and your assistant's name where their labels start. It
	 * opens the server menu (serverMenu.ts). The icons at the row's end
	 * search and hide the sidebar (WindowHeader).
	 *
	 * With the sidebar hidden the ∴ is still the way to that menu, so the
	 * main header (ActionToolbar) and the tabs on top (TabStrip) start with
	 * it, as a square with no name.
	 *
	 * In the Mac app, where the window's buttons take the start of the row,
	 * the ∴ stands alone as a square before the row's icons, opening the
	 * same menu.
	 *
	 * After the name stands a ⌄, as on the phone's menu (MobileDrawer), so the
	 * name reads as a menu. It comes and goes with the name.
	 *
	 * The window header places it and gives it its width. The app's opening
	 * scales the dots (`.header-mark .mark-dot`, routes/(app)/+layout.svelte).
	 */
	import { sidebarState, SIDEBAR_INSET } from '$lib/stores/sidebarState.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import { onMount } from 'svelte';
	import { assistantName } from '$lib/stores/assistantName.svelte';
	import Icon from '$lib/components/Icon.svelte';

	let {
		width,
		named = true,
	}: {
		width: number;
		named?: boolean;
	} = $props();

	const open = $derived(!sidebarState.collapsed);
	/** Laid out as a row (∴ then the name) only when it shows the name. */
	const asRow = $derived(open && named);
	/** A sidebar row's own inset (HomePanel `.panel-row`), so the ∴ stands on
	 *  the column of the rows' icons and the name on the column of their labels. */
	const ROW_INSET = 8;

	const name = $derived(assistantName.name);
	onMount(() => void assistantName.load());

	/** How far a sidebar row stands in from the column's edge (UnifiedSidebar). */
	const COLUMN_INSET = 4;

	let menuOpen = $state(false);
	$effect(() => {
		if (!contextMenu.visible) menuOpen = false;
	});
	// The sidebar's list steps back while the menu is up, as it does behind
	// the New menu (WindowHeader).
	// Only the mark whose menu is open says so: the hidden sidebar's header
	// has a mark of its own.
	$effect(() => {
		if (!menuOpen) return;
		sidebarState.headMenuOpen = true;
		return () => (sidebarState.headMenuOpen = false);
	});

	async function openMenu(el: HTMLElement) {
		if (menuOpen) {
			contextMenu.hide();
			return;
		}
		// Loaded on the first open: the menu is not needed for the first paint.
		const { serverMenuItems } = await import('./serverMenu');
		const items = await serverMenuItems();
		const r = el.getBoundingClientRect();
		// With the sidebar hidden there are no rows to line up with, so the
		// menu opens under the ∴ itself.
		if (!open) {
			contextMenu.show({ x: r.left, y: r.bottom }, items, {
				anchor: { x: r.left, y: r.top, width: r.width, height: r.height },
				placement: 'bottom-start',
			});
			menuOpen = true;
			return;
		}
		// As wide as the sidebar's rows and standing where they stand, like
		// the New menu, wherever in the row the ∴ is.
		const left = SIDEBAR_INSET + COLUMN_INSET;
		contextMenu.show({ x: left, y: r.bottom }, items, {
			anchor: { x: left, y: r.top, width: sidebarState.width - 2 * COLUMN_INSET, height: r.height },
			placement: 'bottom-start',
			fitAnchor: true,
		});
		menuOpen = true;
	}
</script>

<button
	type="button"
	class="header-mark"
	class:sidebar-shown={asRow}
	class:resizing={sidebarState.resizing}
	class:menu-open={menuOpen}
	style:width="{width}px"
	onclick={(e) => void openMenu(e.currentTarget)}
	aria-label={name}
	aria-haspopup="menu"
	aria-expanded={menuOpen}
	style:padding-left="{asRow ? ROW_INSET : (width - 16) / 2}px"
>
	<span class="mark-slot">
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
	</span>
	{#if named}
		<span class="mark-label" aria-hidden="true">{name}</span>
		<Icon icon="mynaui:chevron-down" width={12} class="mark-chev" />
	{/if}
</button>

<style>
	/* As tall as a tab. Laid out like a sidebar row: the ∴, as large as a
	   row's icon, then the name where a row's label starts. Beside the Mac
	   app's window buttons it is a square with the ∴ in the middle (the
	   inset is set inline from the width). */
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

	/* On the desk, as the sidebar's rows are, it has no surface of its own. */
	.header-mark {
		position: relative;
		background: transparent;
		border-radius: var(--sidebar-interactive-radius);
	}

	.mark-slot,
	.mark-label {
		position: relative;
	}

	.header-mark.resizing {
		transition: none;
	}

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

	/* Your assistant's name, where a row's label starts (HomePanel
	   .panel-row). It is a title, so it takes the heading font from
	   Settings · Appearance (`--font-serif-ui`, which pageDisplay sets to
	   your heading face): serif when headings are serif. It comes and goes
	   with the sidebar's words (UnifiedSidebar): in after the sidebar is
	   partly open, out before its edge reaches it. */
	.mark-label {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		font-family: var(--font-serif-ui);
		font-size: var(--chrome-label-font-size);
		line-height: 18px;
		opacity: 0;
		transform: translateX(-4px);
		transition:
			opacity 100ms var(--ease-exit),
			transform 100ms var(--ease-exit);
	}

	/* The open row takes the rows' hover fill under the pointer, coming up
	   fast and going off slow as theirs does, and holds it while its menu
	   is open. The row is as tall as a tab, so a fill on the row itself
	   would be taller than the rows' fills. The fill is drawn
	   inset to the height of Search and Hide beside it (WindowHeader's
	   `--tool-size`), on their line, and keeps a row's corner. */
	.header-mark::before {
		content: "";
		position: absolute;
		inset: calc((var(--chrome-tab-h) - var(--tool-size, 28px)) / 2) 0;
		border-radius: var(--sidebar-interactive-radius);
		background: var(--hover-bg);
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.header-mark:hover::before,
	.header-mark.menu-open::before {
		opacity: 1;
		transition-duration: var(--motion-hover-in);
	}

	.sidebar-shown .mark-label {
		opacity: 1;
		transform: none;
		transition:
			opacity 160ms var(--ease-premium),
			transform 160ms var(--ease-premium);
	}

	/* The ⌄ after the name, dimmer than the name as on the phone. */
	.header-mark :global(.mark-chev) {
		flex: none;
		color: var(--color-foreground-muted);
		opacity: 0;
		transition: opacity 100ms var(--ease-exit);
	}

	.sidebar-shown :global(.mark-chev) {
		opacity: 1;
		transition: opacity 160ms var(--ease-premium);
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
		.mark-label,
		.header-mark :global(.mark-chev) {
			transition: none !important;
		}

		.header-mark:active {
			transform: none;
		}
	}
</style>
