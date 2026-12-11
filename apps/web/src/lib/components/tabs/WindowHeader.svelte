<script lang="ts">
	/**
	 * The sidebar's first row. It stands on the window's top row: the main
	 * view's header (ActionToolbar) and the side pane's strip
	 * (SplitContainer) share its centre line, so the ∴, the page's name and
	 * the side tabs read as one row across the window.
	 *
	 * HeaderMark starts the row: named for your assistant, it opens the
	 * server menu. Three icons stand at the row's end: Search (⌘K), New, and
	 * the one that hides the sidebar (⌘B). New opens the menu of the four
	 * things you can make, under the row and as wide as the sidebar's rows,
	 * and stays pressed while it is open and while the main view is a new
	 * chat, which no Recents row stands for. In the Mac app, where the
	 * traffic lights take the row's start, the ∴ is a square before those
	 * icons. In full screen macOS hides the lights, and the row goes back to
	 * the sidebar's first row, as in a browser.
	 *
	 * The row goes with the sidebar: a hidden sidebar leaves no rail, and the
	 * main header then starts with the lights and the icon that shows the
	 * sidebar again.
	 *
	 * The window's top air, above the cards, is part of the header too, so
	 * it moves the window in the Mac app.
	 */
	import HeaderMark from './HeaderMark.svelte';
	import PanelGlyph from './PanelGlyph.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { sidebarState, SIDEBAR_INSET, CHROME_TAB_PX } from '$lib/stores/sidebarState.svelte';
	import { trafficLights } from '$lib/tauri/trafficLights.svelte';
	import { search } from '$lib/stores/search.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import { createMenuItems } from '$lib/utils/newActions';
	import { isNewChat, isTemporaryRoute } from '$lib/components/chat/state/chatRoute';
	import AtlasIcon, { SHELL_GLYPH_PX } from '$lib/components/sidebar/AtlasIcon.svelte';

	/** How far a sidebar row stands in from the column's edge (UnifiedSidebar). */
	const ROW_INSET_PX = 4;
	/** Between the ∴ and the icons, and between the icons. */
	const TOOL_GAP_PX = 2;
	/** Search, New and the hide icon: the size of a sidebar row's own controls. */
	const TOOL_PX = 28;
	/** The room the three icons take at the row's end, ending as far in as a
	 *  row's controls do. */
	const TOOLS_ROOM_PX = 3 * (TOOL_PX + TOOL_GAP_PX) + (CHROME_TAB_PX - TOOL_PX) / 2;

	const sidebarOpen = $derived(!sidebarState.collapsed);
	const besideLights = $derived(trafficLights.shown);

	/**
	 * Beside the Mac app's lights the ∴ is a square at the row's end, before
	 * the icons. Without them it is the row's start, as wide as the rows
	 * below it leave the icons room for.
	 */
	const leadLeft = $derived(
		besideLights
			? SIDEBAR_INSET + sidebarState.width - ROW_INSET_PX - CHROME_TAB_PX - TOOLS_ROOM_PX
			: SIDEBAR_INSET + ROW_INSET_PX,
	);
	const markWidth = $derived(
		besideLights ? CHROME_TAB_PX : sidebarState.width - 2 * ROW_INSET_PX - TOOLS_ROOM_PX,
	);

	/** The main view is a new chat, empty and not temporary: New stands for it. */
	const onNewChat = $derived.by(() => {
		const route = windowShellStore.main?.route;
		return !!route && isNewChat(route) && !isTemporaryRoute(route);
	});

	let newMenuOpen = $state(false);
	$effect(() => {
		if (!contextMenu.visible) newMenuOpen = false;
	});
	// The rest of the sidebar steps back while the menu is up, as it does
	// behind the server menu (HomePanel's `behind-menu`).
	$effect(() => {
		if (!newMenuOpen) return;
		sidebarState.headMenuOpen = true;
		return () => (sidebarState.headMenuOpen = false);
	});

	/**
	 * Chat, Page, Task and Project, each with its shortcut, under the row and
	 * as wide as the sidebar's rows. Each opens in the main view, as the
	 * shortcuts do, and Chat has the focus, so Enter makes one.
	 */
	function openNewMenu(button: HTMLElement) {
		const r = button.getBoundingClientRect();
		const left = SIDEBAR_INSET + ROW_INSET_PX;
		contextMenu.show(
			{ x: left, y: r.bottom },
			createMenuItems((route, label) => windowShellStore.openTabFromRoute(route, { label }), undefined, { nouns: true }),
			{
				anchor: { x: left, y: r.top, width: sidebarState.width - 2 * ROW_INSET_PX, height: r.height },
				placement: 'bottom-start',
				fitAnchor: true,
				focusFirst: true,
			},
		);
		newMenuOpen = true;
	}
</script>

<!-- The empty parts of the header move the window in the Mac app: the
     attribute marks an element, not its children, so each layer that can be
     the one under the pointer carries it. Buttons do not. -->
<header class="window-header">
	<div class="air" data-tauri-drag-region></div>

	<!-- A press here acts on the main view, as the sidebar does. Hidden, the
	     row is inert, so the main header under it takes the pointer. -->
	<div
		class="row"
		class:shown={sidebarOpen}
		data-tauri-drag-region
		inert={!sidebarOpen}
		style:width="{SIDEBAR_INSET + sidebarState.width}px"
		onpointerdowncapture={() => windowShellStore.setActivePane('left')}
		role="presentation"
	>
		<div
			class="lead"
			data-tauri-drag-region
			style:left="{leadLeft}px"
			style:--tool-gap="{TOOL_GAP_PX}px"
			style:--tool-size="{TOOL_PX}px"
		>
			<HeaderMark width={markWidth} named={!besideLights} />
			<button
				type="button"
				class="row-tool"
				onclick={() => search.show()}
				aria-label="Search"
				data-tip="Search"
				data-tip-key="mod+k"
			>
				<AtlasIcon name="search" size={SHELL_GLYPH_PX} bare />
			</button>
			<button
				type="button"
				class="row-tool"
				class:pressed={newMenuOpen || onNewChat}
				onclick={(e) => openNewMenu(e.currentTarget)}
				aria-label="New"
				aria-haspopup="menu"
				aria-expanded={newMenuOpen}
				data-tip={newMenuOpen ? undefined : 'New'}
			>
				<AtlasIcon name="new" size={SHELL_GLYPH_PX} bare />
			</button>
			<button
				type="button"
				class="row-tool"
				onclick={() => sidebarState.toggle()}
				aria-label="Hide the sidebar"
				data-tip="Hide the sidebar"
				data-tip-key="mod+b"
			>
				<PanelGlyph dir="hide" />
			</button>
		</div>
	</div>
</header>

<style>
	/* Out of the flow: the cards run up to the window's top air beside it,
	   and the sidebar's column starts under the row (UnifiedSidebar). Above
	   the sidebar and the cards, which come later in the page and would
	   otherwise paint over what opens from here (the server menu). */
	.window-header {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		height: 0;
		z-index: var(--z-overlay);
	}

	.air {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		height: var(--window-air);
	}

	/* On the main header's line: as tall as it, and as far down, which is
	   the air and the card's 1px edge. It goes before the sidebar's edge
	   reaches it, as the sidebar's words do, and comes back with them. */
	.row {
		position: absolute;
		top: calc(var(--window-air) + 1px);
		left: 0;
		height: var(--main-header-h);
		opacity: 0;
		pointer-events: none;
		transition: opacity 100ms ease-in;
	}

	.row.shown {
		opacity: 1;
		pointer-events: auto;
		transition: opacity 160ms var(--ease-premium);
	}

	.lead {
		position: absolute;
		top: 0;
		bottom: 0;
		z-index: 1;
		display: flex;
		align-items: center;
		gap: var(--tool-gap);
	}

	/* Search and Hide: squares the size of a row's controls at the row's
	   end. They stand on the desk with the rows, so they have no surface of
	   their own, and tint under the pointer as a row's own button does. */
	.row-tool {
		flex: none;
		width: var(--tool-size);
		height: var(--tool-size);
		padding: 0;
		border: none;
		/* A row control's corner (HomePanel `--row-action-radius`). */
		border-radius: calc(var(--sidebar-interactive-radius) - 3px);
		background: transparent;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		color: var(--sidebar-ink);
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-glass);
	}

	.row-tool:hover {
		color: var(--sidebar-ink-strong);
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	/* New while its menu is open, or while the main view is a new chat: the
	   tint of the selected row, since it stands for the thing on screen. */
	.row-tool.pressed,
	.row-tool.pressed:hover {
		background: var(--active-bg);
		color: var(--sidebar-ink-strong);
	}

	/* Pressed, it sinks, as the header's corner buttons do (design.md,
	   "Motion"), and springs back on release. */
	.row-tool:active {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-press);
	}

	@media (prefers-reduced-motion: reduce) {
		.row,
		.row.shown,
		.row-tool {
			transition: none;
		}
	}
</style>
