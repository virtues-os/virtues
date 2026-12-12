<script lang="ts">
	import { onMount, tick } from "svelte";
	import { glide } from "$lib/actions/glide";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import {
		sidebarState,
		SIDEBAR_COLLAPSE_AT,
		SIDEBAR_MIN_WIDTH,
		SIDEBAR_MAX_WIDTH,
		SIDEBAR_INSET,
		PANE_GAP_PX,
	} from "$lib/stores/sidebarState.svelte";
	import SidebarRail from "./SidebarRail.svelte";
	import { railMove, railPlaces } from "$lib/sidebar/railMove";
	import { search } from "$lib/stores/search.svelte";
	import SidebarFooter from "./SidebarFooter.svelte";
	import HomePanel from "./panels/HomePanel.svelte";
	import { shortcuts } from "$lib/shortcuts/registry.svelte";
	import { newPage, newTask } from "$lib/utils/newActions";
	import { newProject } from "$lib/utils/projectActions";
	import { onSummon, setSummonShortcut, storedSummonChord } from "$lib/tauri/bridge";

	// The rows take one fill that glides to the row under the pointer
	// (lib/actions/glide). The row you are on keeps its own tint, and so does
	// a row a drag left under a stale hover.
	const SIDEBAR_GLIDE = {
		rows: ".panel-row:not(.panel-empty), .group-head",
		skip: (row: HTMLElement) => row.classList.contains("active") || row.classList.contains("stale-hover"),
	};

	// Collapsed state from shared store (also consumed by WindowTabBar)
	const isCollapsed = $derived(sidebarState.collapsed);

	// The palette's open state lives in a store so the phone shell can reach it
	// too; the modal itself mounts once at the app layout. See stores/search.

	// Track if store is ready
	let storeReady = $state(false);

	// Initialize window shell store and keyboard shortcuts
	onMount(() => {
		windowShellStore
			.init()
			.then(() => {
				storeReady = true;
			})
			.catch((err) => {
				console.error("[UnifiedSidebar] Failed to initialize:", err);
				storeReady = true;
			});

		// The OS-global chord. Native has already focused the window by the time
		// this fires; summoning the app and then making you press ⌘K is two
		// steps for one intent, so it opens the palette. Reaching for Virtues
		// from another app is nearly always reaching for something *in* it.
		//
		// `open`, not `toggle`: the chord arrives from outside, where you can't
		// see whether the palette is already up, and a toggle would close it
		// half the time for no reason the user could have predicted.
		let unlistenSummon: (() => void) | null = null;
		let disposed = false;
		void onSummon(() => {
			search.show();
		}).then((un) => {
			// onMount's cleanup may already have run — this resolves a tick late.
			if (disposed) un();
			else unlistenSummon = un;
		});

		// Re-apply the stored rebind. Native binds the default at startup so the
		// chord works before any window exists; this replaces it if the user has
		// chosen another.
		const chord = storedSummonChord();
		void setSummonShortcut(chord);

		// Global shortcuts live in the registry, not in a hand-rolled if-chain.
		// Besides discoverability, the registry matches modifiers exactly — the
		// old chain tested `metaKey && key === 's'` without excluding Shift, so
		// ⌘⇧S collapsed the sidebar as a side effect.
		const unregisterShortcuts = shortcuts.register(
			{
				id: "chat.new-temporary",
				// ⌘⇧T is the browsers' reopen-closed-tab, below. I for incognito.
				keys: "mod+shift+i",
				label: "New temporary chat",
				group: "Create",
				run: handleNewTemporaryChat,
			},
			{
				id: "page.new",
				keys: "mod+shift+n",
				label: "New page",
				group: "Create",
				run: handleNewPage,
			},
			{
				// ⌘⇧T reopens a closed tab, so a task takes E.
				id: "task.new",
				keys: "mod+shift+e",
				label: "New task",
				group: "Create",
				run: handleNewTask,
			},
			{
				// T reopens a closed tab, so a project takes H.
				id: "project.new",
				keys: "mod+shift+h",
				label: "New project",
				group: "Create",
				run: () => newProject((route, label) => windowShellStore.open(route, { label })),
			},
			{
				id: "tab.reopen",
				keys: "mod+shift+t",
				label: "Reopen closed tab",
				group: "Window",
				run: () => void windowShellStore.reopenClosedTab(),
			},
			{
				id: "chat.new",
				keys: "mod+n",
				label: "New chat",
				group: "Create",
				run: handleNewChat,
			},
			{
				id: "sidebar.toggle",
				keys: "mod+b",
				label: "Show or hide the sidebar",
				group: "Window",
				// ⌘B is bold in the composer and the pages editor. Inside a text
				// field the editor keeps it; everywhere else it moves the sidebar.
				allowInInput: false,
				run: toggleCollapse,
			},
			{
				id: "search.toggle",
				keys: "mod+k",
				label: "Ask or search",
				group: "Window",
				run: toggleSearch,
			},
			{
				id: "settings.open",
				keys: "mod+,",
				label: "Open Settings",
				group: "Go to",
				run: openSettings,
			},
			{
				id: "wiki.open",
				keys: "mod+w",
				label: "Open the wiki",
				group: "Go to",
				run: handleWikiOverview,
			},
		);

		return () => {
			disposed = true;
			unlistenSummon?.();
			unregisterShortcuts();
		};
	});

	function toggleSearch() {
		search.toggle();
	}

	function openSettings() {
		void windowShellStore.open("/virtues", { label: "Settings", focusExisting: true });
	}

	function handleWikiOverview() {
		windowShellStore.open("/wiki", { label: "Wiki", focusExisting: true });
	}

	// ⌘N starts a new chat on the surface that has focus (newChat in the
	// window shell store).
	function handleNewChat() {
		windowShellStore.newChat();
	}

	function handleNewTemporaryChat() {
		// Ghost chat — never saved to history
		windowShellStore.open("/?temporary=1", { label: "Temporary chat" });
	}

	function handleNewPage() {
		void newPage((route, label) => windowShellStore.open(route, { label }));
	}

	function handleNewTask() {
		newTask();
	}

	function toggleCollapse() {
		sidebarState.toggle();
	}

	// The sidebar stands flat on the desk, with no panel of its own; the
	// aside carries no inset of its own, and the column supplies its margin
	// (the window's air).
	// It eases in and out on --ease-sidebar, the curve its first row and the
	// main header share, and never springs: an overshoot grows the aside past its final
	// width for a few frames, so the pane beside it jumps out and back and
	// the whole window seems to rubber-band.
	const sidebarClass = $derived.by(() =>
		[
			"sidebar-container relative flex h-full bg-transparent",
			resizing ? "" : "transition-[width] duration-[var(--motion-sidebar)] ease-[var(--ease-sidebar)] motion-reduce:transition-none",
			// The column must not spill while the width animates, so the
			// aside clips; the seam sits inside the aside, in the gap before
			// the pane.
			"z-[1] min-w-0 overflow-hidden",
		].join(" "),
	);

	// ── Resizing the seam ─────────────────────────────────────
	// The aside is the window's air, the column and the gap to the pane.
	// Hidden, it is only the window's air: there is no rail, and the main
	// header's show-sidebar icon (ActionToolbar) or ⌘B brings it back.
	const panelWidth = $derived(sidebarState.width);

	// The icons move between the open column and the rail: measured where
	// they show just before the switch (sidebarState.beforeChange, while
	// the page still shows the old state), slid from there after it. Both
	// are measured from the aside, which stays: the rail mounts and
	// unmounts with the switch, and the hidden column is inert, which
	// railPlaces skips. The slide waits for Svelte to flush the switch
	// (`tick`).
	let asideEl = $state<HTMLElement | null>(null);
	let iconPlaces: Map<string, DOMRect> | null = null;
	let lastCollapsed = sidebarState.collapsed;
	$effect(() =>
		sidebarState.beforeChange(() => {
			iconPlaces = railPlaces(asideEl);
		}),
	);
	$effect(() => {
		const collapsed = isCollapsed;
		if (collapsed === lastCollapsed) return;
		lastCollapsed = collapsed;
		const from = iconPlaces;
		iconPlaces = null;
		if (from) void tick().then(() => railMove(asideEl, from));
	});

	const asideWidth = $derived(isCollapsed ? sidebarState.hiddenWidth : SIDEBAR_INSET + panelWidth + PANE_GAP_PX);

	// TODO(2026-11-22): migrate the seam's drag onto PaneDivider, which the
	// Inbox uses; its click to hide would stay here.
	let resizing = $state(false);
	$effect(() => {
		sidebarState.resizing = resizing;
	});
	let dragStartX = 0;
	let dragStartY = 0;
	let dragStartWidth = 0;
	// The farthest the pointer got from where it pressed, in either axis. A
	// drag out and back ends where it started, so the release point alone
	// can't tell it from a click.
	let dragTravel = 0;
	// The UNCLAMPED width the pointer is asking for. The stored width is clamped
	// to [MIN, MAX], so it can't tell us the user has dragged well past the
	// floor — which is exactly the gesture that should close the sidebar.
	let dragIntent = 0;
	// The pointer is far enough past the floor that releasing will close the
	// sidebar. The grip bends into a chevron and the column dims, so you can
	// see that before you let go.
	let collapseArmed = $state(false);
	// Under this much travel, a press on the seam is a click.
	const CLICK_SLOP_PX = 3;

	function onResizeStart(e: PointerEvent) {
		// The primary button only: a right-click or a two-finger tap would
		// otherwise count as a click on release and hide the sidebar.
		if (e.button !== 0) return;
		hideTip();
		resizing = true;
		dragStartX = e.clientX;
		dragStartY = e.clientY;
		dragStartWidth = sidebarState.width;
		dragIntent = dragStartWidth;
		dragTravel = 0;
		try {
			(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		} catch {
			// Synthetic or already-captured pointers: the drag still works off
			// the move handler, it just won't survive leaving the element.
		}
		e.preventDefault();
	}

	function onResizeMove(e: PointerEvent) {
		if (!resizing) return;
		// No button held means the release went somewhere this element never
		// heard about. End the drag here, or plain hovering would resize.
		if (e.buttons === 0) {
			stopDrag();
			return;
		}
		dragTravel = Math.max(dragTravel, Math.abs(e.clientX - dragStartX), Math.abs(e.clientY - dragStartY));
		dragIntent = dragStartWidth + (e.clientX - dragStartX);
		collapseArmed = dragIntent < SIDEBAR_COLLAPSE_AT;
		// One width per frame: pointer moves come faster than frames, and each
		// width relays out the whole window.
		if (!resizeFrame) {
			resizeFrame = requestAnimationFrame(() => {
				resizeFrame = 0;
				// The setter clamps, so the panel stops at the floor while the
				// pointer keeps going: the drag hits a wall rather than jittering.
				if (resizing) sidebarState.width = dragIntent;
			});
		}
	}
	let resizeFrame = 0;

	function onResizeEnd(e: PointerEvent) {
		if (!resizing) return;
		// Decided on release, not mid-drag: collapsing while the pointer is still
		// down would yank the handle out from under it and drop the capture.
		// A press that never moved is a click, and the tooltip promises a click
		// hides the sidebar. Otherwise release does what the grip showed: it
		// closes only when the grip was armed. Decided before the capture is
		// released, since losing capture ends the drag.
		const clicked = Math.max(dragTravel, Math.abs(e.clientX - dragStartX)) < CLICK_SLOP_PX;
		const close = clicked || collapseArmed;
		stopDrag();
		try {
			(e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
		} catch {
			// Capture can already be gone if the pointer left the window.
		}
		if (close) {
			sidebarState.width = dragStartWidth;
			sidebarState.collapsed = true;
		}
	}

	/** End the drag where it is, deciding nothing. */
	function stopDrag() {
		if (resizeFrame) {
			cancelAnimationFrame(resizeFrame);
			resizeFrame = 0;
			sidebarState.width = dragIntent;
		}
		resizing = false;
		collapseArmed = false;
	}

	// ── The seam's tooltip ────────────────────────────────────
	// Rendered outside the aside: the aside's clip-path would cut it off.
	// Fixed-positioned beside the grip, which sits at the seam's middle.
	const TIP_DELAY_MS = 500;
	let tipAt = $state<{ left: number; top: number } | null>(null);
	let tipTimer: ReturnType<typeof setTimeout> | undefined;

	function showTipSoon(e: PointerEvent) {
		if (resizing) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		clearTimeout(tipTimer);
		tipTimer = setTimeout(() => {
			tipAt = { left: rect.right + 8, top: rect.top + rect.height / 2 };
		}, TIP_DELAY_MS);
	}

	function hideTip() {
		clearTimeout(tipTimer);
		tipAt = null;
	}

	// Collapsing unmounts the seam before pointerleave or pointerup can fire:
	// ⌘B or the header button can close the sidebar mid-drag.
	$effect(() => {
		if (!isCollapsed) return;
		hideTip();
		stopDrag();
	});

	// design.md: any drag affordance needs a keyboard path, because HTML5 drag
	// events don't fire on touch at all.
	function onResizeKey(e: KeyboardEvent) {
		const step = e.shiftKey ? 32 : 16;
		if (e.key === "ArrowLeft") {
			e.preventDefault();
			sidebarState.width = sidebarState.width - step;
		} else if (e.key === "ArrowRight") {
			e.preventDefault();
			sidebarState.width = sidebarState.width + step;
		} else if (e.key === "Home") {
			e.preventDefault();
			sidebarState.resetWidth();
		} else if (e.key === "Enter") {
			e.preventDefault();
			sidebarState.collapsed = true;
		}
	}

	// ── Moving through the column by keyboard ─────────────────────────────
	// Up and Down step through the rows and group heads, Home and End go to
	// the first and last. Tab still moves on to the next control as usual.
	// Alt-arrows move a door or a project, so only bare arrows count.
	const NAV_ROWS = ".panel-row:not(.panel-empty), .group-toggle";

	function onColumnKey(e: KeyboardEvent) {
		if (e.altKey || e.metaKey || e.ctrlKey || e.shiftKey) return;
		if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
		const target = e.target as HTMLElement;
		if (target.closest('input, textarea, [contenteditable="true"]')) return;
		const column = e.currentTarget as HTMLElement;
		const rows = [...column.querySelectorAll<HTMLElement>(NAV_ROWS)].filter((r) => r.offsetParent !== null && !r.closest('[inert]'));
		if (rows.length === 0) return;
		const at = rows.findIndex((r) => r === target || r.contains(target));
		let next = 0;
		if (e.key === 'Home') next = 0;
		else if (e.key === 'End') next = rows.length - 1;
		else if (at < 0) next = 0;
		else next = Math.max(0, Math.min(rows.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)));
		e.preventDefault();
		rows[next].focus();
		rows[next].scrollIntoView({ block: 'nearest' });
	}

	const panelColumnClass = $derived.by(() =>
		[
			"flex flex-col",
			// Transparent: the sidebar stands on the desk.
			"mb-3 ml-3 overflow-hidden",
			"sidebar-column",
			// Dimmed while releasing the seam would close the sidebar.
			collapseArmed ? "armed opacity-50" : "",
		].join(" "),
	);
</script>

<aside bind:this={asideEl} class={sidebarClass} style="width: {asideWidth}px">
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<!-- Hidden, the column is inert: still in the page while the width
	     animates, but out of the Tab order, the pointer's reach and the
	     accessibility tree. It keeps its rows, so nothing is rebuilt when
	     it shows again. -->
	<div class={panelColumnClass} class:closed={isCollapsed} class:handoff={sidebarState.railShown} inert={isCollapsed} style="width: {panelWidth}px; min-width: {panelWidth}px" onkeydown={onColumnKey}>
		<nav class="workspace-nav">
			{#if !storeReady}
				<div class="loading-state">
					<Icon icon="mynaui:spinner" width="16" class="spinner" />
					<span>Loading...</span>
				</div>
			{:else}
				<!-- One list, always: the sidebar never changes. Every door opens
				     a page, and a page that has sections carries their list
				     itself (the Wiki's index, Sources' tabs, Setup's
				     step strip). -->
				<div class="panel-body" use:glide={SIDEBAR_GLIDE}>
					<HomePanel />
				</div>
			{/if}
		</nav>

		<SidebarFooter />
	</div>

	{#if sidebarState.railShown}
		<div class="rail-slot" style="width: {sidebarState.hiddenWidth - PANE_GAP_PX}px">
			<SidebarRail />
		</div>
	{/if}

	{#if !isCollapsed}
		<!-- The seam is the handle: the gap between the sidebar and the
		     page, with the grip centred in it, the way the gutter works
		     between two panes in split. Click hides, drag resizes. -->
		<!-- A focusable separator with a value is a widget (arrow keys resize),
		     which Svelte's rule doesn't recognise; SplitContainer's gutters
		     carry the same ignore. -->
		<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
		<div
			class="sidebar-resizer"
			class:dragging={resizing}
			class:armed={collapseArmed}
			role="separator"
			aria-orientation="vertical"
			aria-label="Resize the sidebar"
			aria-describedby={tipAt ? "sidebar-seam-tip" : undefined}
			aria-valuenow={panelWidth}
			aria-valuemin={SIDEBAR_MIN_WIDTH}
			aria-valuemax={SIDEBAR_MAX_WIDTH}
			tabindex="0"
			onpointerenter={showTipSoon}
			onpointerleave={hideTip}
			onpointerdown={onResizeStart}
			onpointermove={onResizeMove}
			onpointerup={onResizeEnd}
			onpointercancel={() => resizing && stopDrag()}
			onlostpointercapture={() => resizing && stopDrag()}
			onkeydown={onResizeKey}
		><span class="sidebar-resizer-grip" aria-hidden="true"></span></div>
	{/if}
</aside>

{#if tipAt && !isCollapsed}
	<div
		id="sidebar-seam-tip"
		class="seam-tip"
		role="tooltip"
		style="left: {tipAt.left}px; top: {tipAt.top}px"
	>
		<span class="seam-tip-action">
			Hide sidebar <kbd>{shortcuts.format("mod+b")}</kbd>
		</span>
		<span class="seam-tip-hint">Drag to resize</span>
	</div>
{/if}


<style>
	@reference "../../../app.css";
	@reference "$lib/styles/sidebar.css";


	/* The hit area. It paints nothing.

	   The page starts at the aside's right edge, and the 10px gap before it
	   is the seam. The hit area is the whole gap and 1px of the column, and
	   runs from the window's top air to its bottom air, as the cards do. */
	.sidebar-resizer {
		position: absolute;
		top: var(--window-air);
		bottom: var(--window-air);
		right: 0;
		width: 11px;
		z-index: 20;
		cursor: col-resize;
		touch-action: none;
		background: transparent;
	}

	/* The grip: a pill centred on the line, hidden until the pointer finds
	   the seam, so at rest there is only the line. It fades in and lengthens
	   on approach and takes the accent only while held. The line runs 5 to
	   6px in from the hit area's right edge, so a 4px pill 3.5px in from
	   that edge is centred on it. Same object as the split gutter's grip.

	   The pill is drawn as two halves so it can bend into a chevron. Each
	   half runs from one end to 2px past the middle, so their round ends
	   overlap exactly there and the straight pill reads as one piece. */
	.sidebar-resizer-grip {
		position: absolute;
		top: 50%;
		right: 3.5px;
		width: 4px;
		height: 32px;
		transform: translateY(-50%);
		opacity: 0;
		pointer-events: none;
		z-index: 1;
		transition:
			opacity var(--motion-state) var(--ease-premium),
			height var(--motion-state) var(--ease-premium),
			transform var(--motion-state) var(--ease-premium);
	}

	.sidebar-resizer-grip::before,
	.sidebar-resizer-grip::after {
		content: "";
		position: absolute;
		left: 0;
		width: 100%;
		height: calc(50% + 2px);
		border-radius: var(--radius-full);
		background: var(--color-foreground-subtle);
		transition:
			transform var(--motion-state) var(--ease-premium),
			background-color var(--motion-state) var(--ease-premium);
	}

	/* Each half turns about the centre of its round end at the middle. */
	.sidebar-resizer-grip::before {
		top: 0;
		transform-origin: 50% calc(100% - 2px);
	}

	.sidebar-resizer-grip::after {
		bottom: 0;
		transform-origin: 50% 2px;
	}

	.sidebar-resizer:hover .sidebar-resizer-grip,
	.sidebar-resizer:focus-visible .sidebar-resizer-grip {
		opacity: 1;
		height: 40px;
	}

	/* Held: the accent says you have it, and it changes with no easing. */
	.sidebar-resizer.dragging .sidebar-resizer-grip {
		opacity: 1;
		height: 40px;
	}

	.sidebar-resizer.dragging .sidebar-resizer-grip::before,
	.sidebar-resizer.dragging .sidebar-resizer-grip::after {
		background: var(--color-primary);
		transition: transform var(--motion-state) var(--ease-premium);
	}

	/* Armed: releasing now closes the sidebar. The grip shortens and bends
	   into a chevron pointing the way the sidebar will go. It moves 4px left
	   so the chevron's open ends stay inside the aside's clip. */
	.sidebar-resizer.armed .sidebar-resizer-grip {
		height: 24px;
		transform: translate(-4px, -50%);
	}

	.sidebar-resizer.armed .sidebar-resizer-grip::before {
		transform: rotate(35deg);
	}

	.sidebar-resizer.armed .sidebar-resizer-grip::after {
		transform: rotate(-35deg);
	}

	/* Beside the grip, vertically centred on it. A hairline card on the
	   surface, like every other card — no shadow. */
	.seam-tip {
		position: fixed;
		z-index: var(--z-tooltip);
		transform: translateY(-50%);
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 8px 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: var(--color-surface-elevated);
		color: var(--color-foreground);
		font-size: 13px;
		line-height: 1.3;
		white-space: nowrap;
		pointer-events: none;
		animation: seam-tip-in var(--motion-exit) var(--ease-premium);
	}

	.seam-tip-action {
		display: flex;
		align-items: baseline;
		gap: 12px;
	}

	.seam-tip kbd {
		font-family: inherit;
		color: var(--color-foreground-subtle);
	}

	.seam-tip-hint {
		color: var(--color-foreground-subtle);
	}

	@keyframes seam-tip-in {
		from { opacity: 0; }
		to { opacity: 1; }
	}

	@media (prefers-reduced-motion: reduce) {
		.sidebar-resizer-grip,
		.sidebar-resizer-grip::before,
		.sidebar-resizer-grip::after {
			transition: none;
		}
		.seam-tip {
			animation: none;
		}
	}

	/* Hiding: the column fades in 100ms, before the sidebar's edge
	   reaches its words, so no word is seen clipped.

	   Showing, the words come in together beside their glyphs as the panel
	   opens, not after it and not row by row: all of them fade in and
	   slide 8px from the left over 280ms, starting 40ms in, as the panel
	   has begun to move. No blur: a filter gives each word a layer of its
	   own, dozens of them in the frame the sidebar starts to move. */
	.sidebar-column :global(:is(.panel-row-text, .sidebar-label, .door-meta, .group-head, .recent-zone)) {
		transition:
			opacity 280ms var(--ease-premium) 40ms,
			transform 280ms var(--ease-premium) 40ms;
	}

	.closed :global(:is(.panel-row-text, .sidebar-label, .door-meta, .group-head, .recent-zone)) {
		opacity: 0;
		transform: translateX(-8px);
		transition:
			opacity 100ms var(--ease-exit),
			transform 100ms var(--ease-exit);
	}

	/* The column starts under the sidebar's first row (WindowHeader), which
	   stands on the main header's line: its first door is as close under
	   that row's controls as the rows stand to each other. */
	.sidebar-column {
		position: relative;
		z-index: 1;
		/* Nothing in the sidebar is text to select. Its rows already say
		   so, but the space between its sections did not, and a selection
		   dragged across the window painted those gaps in the highlight. */
		user-select: none;
		-webkit-user-select: none;
		margin-top: calc(var(--window-air) + 1px + (var(--main-header-h) + var(--chrome-tab-h)) / 2 + 4px);
	}

	/* The rail takes the closed column's place, from the window's edge, its
	   icons where the column's rows put theirs (SIDEBAR_RAIL_PX). */
	.rail-slot {
		position: absolute;
		left: 0;
		top: 0;
		z-index: 2;
		padding-left: calc(var(--window-air) + 4px);
		display: flex;
		justify-content: center;
	}

	/* Hiding, the column fades out. Showing, it is there at once: its words
	   fade in on their own (above), and its icons are the rail's, which
	   slide to their places (railMove), so a fade on the column would dim
	   icons that were in full view a frame before. */
	.sidebar-column.closed {
		opacity: 0;
		transition: opacity 100ms var(--ease-exit);
	}

	.sidebar-column.armed {
		transition: opacity 150ms var(--ease-premium);
	}

	/* With the rail, the rail's copy of each icon takes over the moment
	   the sidebar hides, so the column's copy goes at once instead of
	   fading out beside it. */
	.sidebar-column.closed.handoff :global([data-rail-key]) {
		visibility: hidden;
	}

	/* Rows stand 4px apart, open or closed. */
	.sidebar-column :global(:is(.panel-doors, .sidebar-expandable-inner)) {
		gap: 4px;
	}

	.sidebar-column :global(.panel-row) {
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			opacity var(--motion-hover-out) var(--ease-premium);
	}

	@media (prefers-reduced-motion: reduce) {
		.sidebar-column,
		.sidebar-column.closed,
		.sidebar-column :global(:is(.panel-row-text, .sidebar-label, .door-meta, .group-head, .recent-zone)),
		.sidebar-column.closed :global(:is(.panel-row-text, .sidebar-label, .door-meta, .group-head, .recent-zone)),
		.sidebar-column :global(.panel-row) {
			transition: none;
		}
	}

	.workspace-nav {
		flex: 1;
		min-height: 0;
		overflow: hidden;
		/* The body below owns the inset, so the column adds none: two nested
		   paddings are how the "one left edge" rule quietly breaks. */
		padding: 0;
	}

	/* The rows stand 4px in from the column's sides, then each row's 8px,
	   so icons start 12px in. The ∴ above them stands on the
	   same column (HeaderMark). */
	.panel-body {
		/* The hover fill (glide) is placed in this box and drawn
		   behind its rows. */
		position: relative;
		isolation: isolate;
		height: 100%;
		min-height: 0;
		/* No scrolling: Recent shows only the rows that fit (HomePanel). */
		overflow: hidden;
		padding: 0 4px 12px;
	}

	.loading-state {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 12px;
		color: var(--color-foreground-subtle);
		font-size: 13px;
	}

	.spinner { animation: virtues-spin 1s linear infinite; }
</style>
