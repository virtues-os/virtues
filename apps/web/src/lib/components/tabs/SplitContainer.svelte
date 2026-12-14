<script lang="ts">
	import { dndzone } from "svelte-dnd-action";
	import type { DndEvent } from "svelte-dnd-action";
	import {
		windowShellStore,
		SIDE_PANE_PX,
		SIDE_PANE_MIN_PX,
		sidePaneWidthIn,
		type Surface,
	} from "$lib/stores/window-shell.svelte";
	import ActionToolbar from "./ActionToolbar.svelte";
	import WindowTabBar from "./WindowTabBar.svelte";
	import SwipeNav from "./SwipeNav.svelte";
	import {
		dndManager,
		MENTION_DROP_ATTR,
		type DndTabItem,
		type ZoneId,
	} from "$lib/stores/dndManager.svelte";
	import { zoneTakes } from "$lib/actions/dropZone";
	import { draggedMentionLabel, droppedMention, isMentionDrag } from "$lib/utils/projectActions";
	import { openSite, openWebLink } from "$lib/utils/webLinks";
	import TabContent from "./TabContent.svelte";
	import { arrive } from "$lib/tabs/arrive";
	import { mountedTabs, touch } from "$lib/tabs/keepAlive";
	import { onMount, untrack } from "svelte";
	import { listenForBrowserOpen } from "./browserPaneListener";
	import ChatView from "./views/ChatView.svelte";
	import Background from "$lib/components/Background.svelte";
	import { homeShown } from "$lib/stores/homeShown.svelte";
	import { pageWidth } from "$lib/stores/pageWidth.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import type { Tab } from "$lib/tabs/types";
	import { sidebarState } from "$lib/stores/sidebarState.svelte";
	import { motionMs } from "$lib/utils/motion";

	/**
	 * The main view and the side pane (window-shell). The main view shows the
	 * main item; the side pane, on the right, shows the tab in front of the
	 * item's side set while the set is open. Each is a card on the desk. The
	 * side card's first row is its strip (WindowTabBar), level with the main
	 * header, and its view starts under it.
	 *
	 * The picture (the background setting, Background.svelte) shows only
	 * while the main view is a new chat. It is drawn in the main card, under
	 * the view, so the sidebar and the side card stay on the plain desk.
	 */
	let isResizing = $state(false);
	let containerRef = $state<HTMLElement | null>(null);
	let containerWidth = $state(0);

	// A side tab dropped on the main view becomes its item.
	let mainDropItems = $state<DndTabItem[]>([]);
	const mainZoneId: ZoneId = { type: "split-overlay", surface: "main" };

	/** Within this many pixels of the side pane's usual width, the divider settles on it. */
	const SNAP_PX = 12;
	// Whether the side pane shows
	const sideOpen = $derived(windowShellStore.sideOpen);

	// Track isDragging reactively via direct session access
	// Public session property enables Svelte 5 fine-grained reactivity
	const isDragging = $derived(dndManager.session !== null);
	// The surface the dragged tab is on. Its own surface takes no drop: the
	// move would change nothing.
	const dragFrom = $derived(dndManager.session?.sourceZone.surface ?? null);
	// Over a chat composer the tab is mentioned there instead
	// (`MENTION_DROP_ATTR`), so neither half takes it.
	const overComposer = $derived(dndManager.mentionTarget !== null);
	const mainTakesDrop = $derived(isDragging && !overComposer && sideOpen && dragFrom === "side");

	// A strip tab dropped on the side pane, or on the right of the main view
	// while the pane is closed, opens beside (`moveBeside`). The zone is the
	// side pane's width either way, so its tint shows where the tab will be.
	let sideDropItems = $state<DndTabItem[]>([]);
	const sideZoneId: ZoneId = { type: "split-overlay", surface: "side" };
	const sideTakesDrop = $derived(
		isDragging &&
			!overComposer &&
			dragFrom === "strip" &&
			windowShellStore.canMoveBeside(dndManager.session?.item.id ?? ""),
	);

	// Over a pane that will take it, the dragged tab straightens to say so.
	$effect(() => {
		dndManager.setOverPane(mainDropItems.length > 0 || sideDropItems.length > 0);
	});

	const mainTab = $derived(windowShellStore.main);
	const mainTabId = $derived(mainTab?.id ?? null);
	const sideTabId = $derived(sideOpen ? (windowShellStore.sideTab?.id ?? null) : null);

	// What each pane's card shows under its view. Read from stores rather
	// than with `:has()` on the container, which re-matched whenever a tab
	// switch changed `data-active` and so restyled the whole split.
	const NEW_CHAT_SLOT = "new-chat-main";
	const mainShownId = $derived(mainTabId ?? NEW_CHAT_SLOT);
	const fits = (id: string | null) => !!id && !mobileLayout.isMobile && !!pageWidth.fitWidthFor(id);

	// Every tab the shell holds — the main items on the window's Back, every
	// side set, the browser — in one keyed {#each}, so a view keeps its
	// component when it moves between the main view and the side pane.
	const allTabs = $derived(windowShellStore.getAllTabs());
	// The slots are rendered in the order the tabs were made, never in the
	// shell's order: Open here moves a tab from a side set to the main items,
	// and a keyed {#each} moves a reordered slot's node, which drops the
	// transition carrying it to its new place.
	const slotTabs = $derived(
		[...allTabs].sort((a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id)),
	);

	// Which hidden tabs keep their view mounted ($lib/tabs/keepAlive). The
	// visible ones always do; the recency list decides the rest.
	const visibleTabIds = $derived(
		[mainTabId, sideTabId].filter((id): id is string => !!id),
	);
	let recentTabIds = $state<string[]>([]);
	$effect(() => {
		const visible = visibleTabIds;
		untrack(() => (recentTabIds = touch(recentTabIds, visible)));
	});
	const wantedTabIds = $derived(mountedTabs(allTabs, visibleTabIds, recentTabIds));
	// A tab that joins the set mounts at once; one that leaves it unmounts
	// when the window is idle. Unmounting the oldest kept tab inside the
	// switch that pushed it out tore down its editor or transcript in the
	// click's own frame.
	let mountedTabIds = $state<Set<string>>(new Set());
	let dropping = 0;
	$effect(() => {
		const want = wantedTabIds;
		untrack(() => {
			const have = mountedTabIds;
			if ([...want].some((id) => !have.has(id))) mountedTabIds = new Set([...have, ...want]);
			if (![...have].some((id) => !want.has(id))) return;
			cancelIdle(dropping);
			dropping = whenIdle(() => {
				dropping = 0;
				mountedTabIds = new Set([...mountedTabIds].filter((id) => wantedTabIds.has(id)));
			});
		});
	});
	$effect(() => () => cancelIdle(dropping));

	/** Run `fn` when the browser is idle, or within two seconds regardless. */
	function whenIdle(fn: () => void): number {
		return typeof requestIdleCallback === "function"
			? requestIdleCallback(fn, { timeout: 2000 })
			: window.setTimeout(fn, 200);
	}
	function cancelIdle(id: number) {
		if (!id) return;
		if (typeof cancelIdleCallback === "function") cancelIdleCallback(id);
		else clearTimeout(id);
	}

	/** The widest the side pane can be in this window. */
	const maxSidePx = $derived(sidePaneWidthIn(containerWidth, Infinity));
	/** The side pane's width as drawn: its saved width, kept inside the window. */
	const sidePx = $derived(sidePaneWidthIn(containerWidth, windowShellStore.sideWidth));

	// ---------------------------------------------------------------------
	// Opening and closing the side pane
	//
	// Both cards are always drawn, and they meet at one hairline, the side
	// card's left edge. With the side pane closed its card is zero wide, so
	// opening it is the card growing out of the window's edge, and closing is
	// the reverse. Everything moves on --motion-layout, the header's strip
	// included.
	//
	// A view that appears with its pane is revealed with its card's edge; a
	// view that goes with its pane is clipped away with it. When the side
	// that stays is the right one, the right card grows over the whole window
	// and the panes swap back, unseen, once it has.
	// ---------------------------------------------------------------------

	type Side = "left" | "right";
	/** The side card's width (a CSS length). The main card takes the rest. */
	type Frame = { right: string };
	type Leaving = { id: string; side: Side; frame: Frame; clip: boolean };
	type Entering = { side: Side; clip: boolean };
	type Motion = {
		leaving: Leaving[];
		entering: Map<string, Entering>;
		/** The tab that keeps the window when the right side survives. */
		survivor: string | null;
	};

	const WHOLE: Frame = { right: "0px" };
	const RIGHT_WHOLE: Frame = { right: "100%" };
	/** How much of the window the side card has: none, its own width, or all of it. */
	const reach = (f: Frame) => (f.right === "0px" ? 0 : f.right === "100%" ? 2 : 1);

	let motion = $state<Motion | null>(null);
	/** One frame with transitions off, for the unseen swap back. */
	let settling = $state(false);
	let motionTimer: ReturnType<typeof setTimeout> | undefined;

	const storeFrame = $derived<Frame>(
		sideOpen ? { right: `${sidePx}px` } : WHOLE,
	);
	const frame = $derived<Frame>(motion?.survivor ? RIGHT_WHOLE : storeFrame);

	function sideOf(tabId: string): Side {
		if (motion?.survivor === tabId) return "right";
		return sideOpen && windowShellStore.surfaceOf(tabId) === "side"
			? "right"
			: "left";
	}

	/**
	 * A view's box inside its card, inside the card's 1px border on both
	 * sides. A side view starts under the strip.
	 */
	function slotBox(side: Side, f: Frame): { left: string; width: string; top: string } {
		if (side === "left") {
			return { left: "1px", width: `calc(100% - ${f.right} - 2px)`, top: "1px" };
		}
		return {
			left: `calc(100% - ${f.right} + 1px)`,
			width: `calc(${f.right} - 2px)`,
			top: "calc(1px + var(--main-header-h, 48px))",
		};
	}

	type Arrangement = {
		split: boolean;
		frame: Frame;
		visible: Map<string, Side>;
		panes: Map<string, string | null>;
	};
	// Plain: only read to compare the arrangement before a change with after.
	let previous: Arrangement | null = null;

	function layoutMs(): number {
		return motionMs("--motion-layout", 300);
	}

	function startMotion(before: Arrangement, after: Arrangement) {
		const splitChanged = before.split !== after.split;
		const moved = [...after.panes].some(
			([id, pane]) => before.panes.has(id) && before.panes.get(id) !== pane,
		);
		if (!splitChanged && !moved) return;

		let survivor: string | null = null;
		if (before.split && !after.split) {
			const [kept] = after.visible.keys();
			if (kept && before.visible.get(kept) === "right") survivor = kept;
		}
		const to = survivor ? RIGHT_WHOLE : after.frame;
		const from = before.frame;
		// The main card grows as the side card shrinks, and the other way.
		const grew = (side: Side) => (side === "right" ? reach(to) > reach(from) : reach(to) < reach(from));
		const shrank = (side: Side) => (side === "right" ? reach(to) < reach(from) : reach(to) > reach(from));

		const leaving: Leaving[] = [];
		for (const [id, side] of before.visible) {
			if (after.visible.has(id) || !after.panes.has(id)) continue;
			leaving.push({ id, side, frame: from, clip: shrank(side) });
		}
		const entering = new Map<string, Entering>();
		for (const [id, side] of after.visible) {
			if (before.visible.has(id)) continue;
			entering.set(id, { side, clip: grew(side) });
		}

		clearTimeout(motionTimer);
		settling = false;
		motion = { leaving, entering, survivor };
		motionTimer = setTimeout(endMotion, layoutMs() + 40);
	}

	function endMotion() {
		if (!motion) return;
		const swap = motion.survivor !== null;
		motion = null;
		if (!swap) return;
		settling = true;
		requestAnimationFrame(() =>
			requestAnimationFrame(() => (settling = false)),
		);
	}

	$effect.pre(() => {
		const visible = new Map<string, Side>();
		if (mainTabId) visible.set(mainTabId, "left");
		if (sideTabId) visible.set(sideTabId, "right");
		const next: Arrangement = {
			split: sideOpen,
			frame: storeFrame,
			visible,
			panes: new Map(allTabs.map((t) => [t.id, windowShellStore.surfaceOf(t.id)])),
		};
		untrack(() => {
			if (previous) {
				if (!isResizing) startMotion(previous, next);
			}
			previous = next;
		});
	});

	onMount(() => () => clearTimeout(motionTimer));

	// TODO(2026-11-22): migrate the divider onto PaneDivider, which the Inbox
	// uses; its snap to the middle and percent widths would become props.
	// The divider's drag works as the sidebar seam's does: pointer events with
	// capture on the handle, so the drag follows the pointer anywhere, works
	// with touch, and ends however it is interrupted.
	function handleDividerDown(e: PointerEvent) {
		// The primary button only: a right-click is not a drag.
		if (!sideOpen || e.button !== 0) return;
		e.preventDefault();
		isResizing = true;
		windowShellStore.sideResizing = true;
		try {
			(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		} catch {
			// Synthetic or already-captured pointers: the move handler still
			// follows while the pointer is over the handle.
		}
	}

	function handleDividerMove(e: PointerEvent) {
		if (!isResizing || !containerRef || !sideOpen) return;
		// No button held means the release went somewhere the handle never
		// heard about, such as another app after ⌘-Tab. End the drag here.
		if (e.buttons === 0) {
			stopResize();
			return;
		}

		const rect = containerRef.getBoundingClientRect();
		setSideWidth(rect.right - e.clientX);
	}

	function handleDividerUp(e: PointerEvent) {
		if (!isResizing) return;
		stopResize();
		try {
			(e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
		} catch {
			// Capture can already be gone if the pointer left the window.
		}
	}

	function stopResize() {
		isResizing = false;
		windowShellStore.sideResizing = false;
	}

	// The split can close mid-drag (the browser's Back, for one), and then the
	// handle stops taking pointer events before its release arrives.
	$effect(() => {
		if (!sideOpen) stopResize();
	});

	/**
	 * Size the side pane to `px`, between SIDE_PANE_MIN_PX and the room the
	 * main view leaves it, settling on its usual width when it comes within
	 * SNAP_PX of it.
	 */
	function setSideWidth(px: number) {
		let next = Math.max(SIDE_PANE_MIN_PX, Math.min(maxSidePx, px));
		if (Math.abs(next - SIDE_PANE_PX) < SNAP_PX) next = SIDE_PANE_PX;
		windowShellStore.setSideWidth(next);
	}

	function handleDividerKey(e: KeyboardEvent) {
		if (!sideOpen) return;
		const step = e.shiftKey ? 40 : 8;
		if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
			e.preventDefault();
			setSideWidth(sidePx + (e.key === "ArrowLeft" ? step : -step));
		} else if (e.key === "Home") {
			e.preventDefault();
			windowShellStore.setSideWidth(SIDE_PANE_PX);
		}
	}

	/**
	 * A page that fits its content leaves background either side of it
	 * (TabContent's `.fit`). A wheel over that background scrolls the page,
	 * as it would over the page itself: it goes to the scroller under the
	 * same height at the page's middle.
	 */
	function scrollFromMargin(e: WheelEvent) {
		const slot = e.currentTarget as HTMLElement;
		if (e.target !== slot) return;
		const page = slot.querySelector<HTMLElement>(":scope > .tab-content.fit");
		if (!page) return;
		const r = page.getBoundingClientRect();
		let el = document.elementFromPoint(r.left + r.width / 2, e.clientY) as HTMLElement | null;
		while (el && el !== page) {
			const { overflowY } = getComputedStyle(el);
			if ((overflowY === "auto" || overflowY === "scroll") && el.scrollHeight > el.clientHeight) break;
			el = el.parentElement;
		}
		if (!el || el === page) return;
		const unit = e.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16 : e.deltaMode === WheelEvent.DOM_DELTA_PAGE ? el.clientHeight : 1;
		el.scrollBy({ top: e.deltaY * unit, left: 0 });
	}

	function focusSurface(surface: Surface) {
		if (!sideOpen) return;
		windowShellStore.setFocus(surface);
	}

	// svelte-dnd-action handlers delegated to centralized dndManager
	function handleMainDndConsider(e: CustomEvent<DndEvent<DndTabItem>>) {
		// Pass current items as originalItems (overlays don't initiate drags but receive DRAG_STARTED broadcasts)
		dndManager.handleConsider(
			e,
			mainZoneId,
			(items) => {
				mainDropItems = items;
			},
			mainDropItems,
		);
	}

	async function handleMainDndFinalize(e: CustomEvent<DndEvent<DndTabItem>>) {
		await dndManager.handleFinalize(e, mainZoneId, (items) => {
			mainDropItems = items;
		});
		mainDropItems = [];
	}

	function handleSideDndConsider(e: CustomEvent<DndEvent<DndTabItem>>) {
		dndManager.handleConsider(
			e,
			sideZoneId,
			(items) => {
				sideDropItems = items;
			},
			sideDropItems,
		);
	}

	async function handleSideDndFinalize(e: CustomEvent<DndEvent<DndTabItem>>) {
		await dndManager.handleFinalize(e, sideZoneId, (items) => {
			sideDropItems = items;
		});
		sideDropItems = [];
	}

	// ---------------------------------------------------------------------
	// A row dragged from the sidebar
	//
	// A row (anything that drags as a mention, `setMentionDrag`) opens where
	// it is let go, with the same zones a dragged tab lights up: on the side
	// pane, or on the right of the main view while the pane is closed, it
	// opens beside; on the main view it opens there. A place inside a view
	// that takes the row keeps it: the chat composer mentions it and a
	// project files it. The listeners run in the capture phase, so a page's
	// editor under a zone never sees the row and draws no caret for it.
	// ---------------------------------------------------------------------

	/** The zone a dragged row is over, or null. */
	let rowOver = $state<Surface | null>(null);
	let rowTimer: ReturnType<typeof setTimeout> | undefined;

	function rowZone(e: DragEvent): Surface | null {
		const data = e.dataTransfer;
		if (!data || mobileLayout.isMobile || !isMentionDrag(e) || draggedMentionLabel() === null) return null;
		const el = e.target instanceof Element ? e.target : null;
		if (el && (el.closest(`[${MENTION_DROP_ATTR}]`) || zoneTakes(el, data))) return null;
		const box = containerRef?.getBoundingClientRect();
		if (!box) return null;
		return e.clientX >= box.right - sidePx ? "side" : "main";
	}

	/** The cursor for a row: a link where the row allows one, as rows do. */
	function rowEffect(data: DataTransfer): DataTransfer["dropEffect"] {
		const allowed = data.effectAllowed.toLowerCase();
		if (allowed === "all" || allowed === "uninitialized" || allowed.includes("link")) return "link";
		return allowed.includes("move") ? "move" : "copy";
	}

	function overRow(e: DragEvent) {
		const zone = rowZone(e);
		if (zone !== rowOver) rowOver = zone;
		clearTimeout(rowTimer);
		if (!zone || !e.dataTransfer) return;
		e.preventDefault();
		e.stopPropagation();
		e.dataTransfer.dropEffect = rowEffect(e.dataTransfer);
		// The browser repeats dragover while the row is held still, so when
		// they stop it has left the window or been let go.
		rowTimer = setTimeout(() => (rowOver = null), 150);
	}

	function dropRow(e: DragEvent) {
		const zone = rowZone(e);
		clearTimeout(rowTimer);
		rowOver = null;
		if (!zone) return;
		e.preventDefault();
		e.stopPropagation();
		const row = droppedMention(e);
		if (row) openRow(row.url, row.label, zone);
	}

	function openRow(url: string, label: string, zone: Surface) {
		if (/^https?:\/\//.test(url)) {
			void openSite(url, zone).then((opened) => {
				if (!opened) void openWebLink(url);
			});
			return;
		}
		if (zone === "side") windowShellStore.openBeside(url, { label });
		else windowShellStore.open(url, { label, focusExisting: true, surface: "main" });
	}

	// The assistant's browser_open, and "Log in to Instagram", open the Browser beside
	// the current view (Mac).
	onMount(() => {
		let off: (() => void) | undefined;
		void listenForBrowserOpen().then((f) => (off = f));
		return () => off?.();
	});
</script>

<div
	class="split-container"
	bind:this={containerRef}
	bind:clientWidth={containerWidth}
	class:dragging={isResizing}
	class:split-enabled={sideOpen}
	class:strip={sidebarState.railShown && !mobileLayout.isMobile}
	class:in-motion={motion !== null}
	class:settling
	style:--right-width={frame.right}
	ondragentercapture={overRow}
	ondragovercapture={overRow}
	ondropcapture={dropRow}
>
	<!-- The drop zones over the main view and the side pane, always mounted
	     so svelte-dnd-action registers them before a drag starts. The main
	     zone takes a side tab, which becomes the main item; the side zone
	     takes a strip tab, which opens beside. Each tints its card's shape
	     while a tab or a sidebar row is over it. A zone renders no children:
	     svelte-dnd-action treats a zone's children as its items. -->
	<div
		class="drag-overlays"
		class:visible={isDragging || rowOver !== null}
		class:rows={rowOver !== null}
		style:--beside-width="{sidePx}px"
	>
		<div
			class="drag-overlay left"
			class:active={mainDropItems.length > 0 || rowOver === "main"}
			role="presentation"
			use:dndzone={{
				items: mainDropItems,
				type: "tab",
				flipDurationMs: 0,
				dragDisabled: true,
				dropFromOthersDisabled: !mainTakesDrop,
				dropAnimationDisabled: true,
				dropTargetStyle: {},
			}}
			onconsider={handleMainDndConsider}
			onfinalize={handleMainDndFinalize}
		></div>
		<div
			class="drag-overlay right"
			class:active={sideDropItems.length > 0 || rowOver === "side"}
			role="presentation"
			use:dndzone={{
				items: sideDropItems,
				type: "tab",
				flipDurationMs: 0,
				dragDisabled: true,
				dropFromOthersDisabled: !sideTakesDrop,
				dropAnimationDisabled: true,
				dropTargetStyle: {},
			}}
			onconsider={handleSideDndConsider}
			onfinalize={handleSideDndFinalize}
		></div>
	</div>

	<!-- The main view's card and a click zone. The views are the slots
	     below; the card draws only the picture under a new chat. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions -->
	<div
		class="pane-shell left-pane"
		class:fit={fits(mainShownId)}
		class:active={!sideOpen || windowShellStore.focus === "main"}
		class:collapsed={frame.right === "100%"}
		style:width="calc(100% - {frame.right})"
		onclick={() => focusSurface("main")}
		onkeydown={(e) => e.key === "Enter" && focusSurface("main")}
		role="region"
		tabindex="0"
		aria-label="Main view"
	>
		<!-- Kept mounted, so a new chat does not load the picture again: it
		     fades in when the main view becomes a new chat and out when the
		     chat begins or another item takes its place. onScene measures
		     words on it by this class. -->
		<div class="window-scene" class:shown={homeShown.has(mainShownId)} aria-hidden="true">
			<Background position="70% 100%" />
		</div>
	</div>

	<!-- Resize Handle (only interactive in split mode) -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions -->
	<div
		class="resize-handle"
		class:dragging={isResizing}
		class:visible={sideOpen}
		onpointerdown={handleDividerDown}
		onpointermove={handleDividerMove}
		onpointerup={handleDividerUp}
		onpointercancel={() => isResizing && stopResize()}
		onlostpointercapture={() => isResizing && stopResize()}
		ondblclick={() => sideOpen && windowShellStore.setSideWidth(SIDE_PANE_PX)}
		onkeydown={handleDividerKey}
		role="separator"
		aria-orientation="vertical"
		aria-label="Resize the side pane. Double-click to reset its width"
		aria-valuenow={sideOpen ? Math.round(sidePx) : undefined}
		aria-valuemin={SIDE_PANE_MIN_PX}
		aria-valuemax={Number.isFinite(maxSidePx) ? Math.round(maxSidePx) : undefined}
		tabindex={sideOpen ? 0 : -1}
	><span class="resize-grip" aria-hidden="true"></span></div>

	<!-- The side pane's card and a click zone, as the main view's. Zero wide
	     while the pane is closed. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions -->
	<div
		class="pane-shell right-pane"
		class:fit={fits(sideTabId)}
		class:active={sideOpen && windowShellStore.focus === "side"}
		class:collapsed={frame.right === "0px"}
		style:width={frame.right}
		onclick={() => focusSurface("side")}
		onkeydown={(e) => e.key === "Enter" && focusSurface("side")}
		role="region"
		tabindex={sideOpen ? 0 : -1}
		aria-label="Side pane"
		aria-hidden={!sideOpen}
	>
		<!-- The strip keeps the pane's own width and is anchored to the
		     window's edge, so the card's moving edge reveals it as the pane
		     opens and covers it as the pane closes. It stays for the close. -->
		{#if sideOpen || motion}
			<div class="side-strip" style:width="{sidePx - 2}px">
				<WindowTabBar clear={fits(sideTabId)} />
			</div>
		{/if}
	</div>

	<!-- Tab Content Layer: single {#each} loop, absolutely positioned in the
	     main card or the side card. When a tab moves between them (Open
	     here), only its box changes, so a mounted view survives the move and
	     slides to its new place. A hidden tab outside the keep-alive set
	     ($lib/tabs/keepAlive) keeps its slot but not its view, and remounts
	     from its route when it is shown again. -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	{#each slotTabs as tab (tab.id)}
		{@const surface = windowShellStore.surfaceOf(tab.id) ?? "main"}
		{@const isActive = tab.id === (surface === "main" ? mainTabId : sideTabId)}
		{@const leaving = isActive ? undefined : motion?.leaving.find((l) => l.id === tab.id)}
		{@const entering = isActive ? motion?.entering.get(tab.id) : undefined}
		{@const side = leaving ? leaving.side : sideOf(tab.id)}
		{@const box = slotBox(side, leaving ? leaving.frame : frame)}
		<div
			class="tab-slot"
			class:home={isActive && homeShown.has(tab.id)}
			use:arrive={{ route: tab.route, active: isActive }}
			data-tab-id={tab.id}
			data-side={side}
			data-active={isActive ? "" : undefined}
			data-kept={isActive || leaving ? undefined : ""}
			inert={!isActive && !leaving}
			data-motion={leaving ? "leave" : entering ? "enter" : undefined}
			data-clip={(leaving?.clip ?? entering?.clip) ? "" : undefined}
			style:left={box.left}
			style:width={box.width}
			style:top={box.top}
			onpointerdown={() => sideOpen && focusSurface(surface)}
			onfocusin={() => isActive && sideOpen && focusSurface(surface)}
			onwheel={scrollFromMargin}
		>
			{#if mountedTabIds.has(tab.id)}
				<TabContent {tab} active={isActive} />
			{/if}
		</div>
	{/each}

	<!-- A window with no main item shows a new chat. The store always keeps
	     one, so this is only the first frame of a broken restore. -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	{#if !mainTab}
		{@const box = slotBox("left", frame)}
		{@const newChatTab = {
			id: NEW_CHAT_SLOT,
			type: "chat",
			label: "New Chat",
			route: "/chat",
			history: ["/chat"],
			historyIndex: 0,
			createdAt: Date.now(),
		} satisfies Tab}
		<div
			class="tab-slot"
			class:home={homeShown.has(NEW_CHAT_SLOT)}
			data-side="left"
			data-active=""
			style:left={box.left}
			style:width={box.width}
			style:top={box.top}
			onpointerdown={() => sideOpen && focusSurface("main")}
		>
			<ActionToolbar tab={newChatTab} />
			<ChatView tab={newChatTab} active={true} />
		</div>
	{/if}

	<SwipeNav container={containerRef} />
</div>

<style>
	.split-container {
		display: flex;
		flex: 1;
		min-height: 0;
		overflow: hidden;
		position: relative;
	}

	.split-container.dragging {
		cursor: col-resize;
		user-select: none;
	}

	/* Pane shells: each is a sheet of paper standing on the desk (`main`
	   is only the window in the app layout), with a 10px corner and a
	   hairline. The paper and the hairline are drawn under the content
	   (`::before`, below), so the shell's own border is clear and only
	   sets the box. The focused pane is told by its active tab, not by its
	   surface.
	   With one pane the right pane is zero wide and faded out, so opening
	   a side is that pane growing in from the window's edge. */
	.pane-shell {
		position: relative;
		display: flex;
		flex-direction: column;
		flex: none;
		min-width: 0;
		overflow: hidden;
		border: 1px solid transparent;
		border-radius: var(--radius-lg);
		transition: width var(--motion-layout) var(--ease-premium);
	}

	/* With the side pane open the two cards meet with no gap: the side
	   card's left edge is the one hairline between them, and the corners
	   at the seam are square, the main card's and its views' included. */
	.split-enabled .left-pane {
		border-right-width: 0;
		border-top-right-radius: 0;
		border-bottom-right-radius: 0;
	}

	.split-enabled .right-pane {
		border-top-left-radius: 0;
		border-bottom-left-radius: 0;
	}

	.split-enabled .tab-slot[data-side="left"] {
		border-top-right-radius: 0;
		border-bottom-right-radius: 0;
	}

	.split-enabled .tab-slot[data-side="right"] {
		border-top-left-radius: 0;
		border-bottom-left-radius: 0;
	}

	/* The picture on a new chat: along the card's bottom, fading up into
	   the paper, or filling the card (Background.svelte). Its headline,
	   composer and cards stand on it. When the window opens the picture
	   settles into place out of a slight zoom, once. Hidden, it stops
	   painting once it has faded. */
	.window-scene {
		--strip-height: 44%;
		--strip-mask: var(--window-scene-mask);
		position: absolute;
		inset: 0;
		pointer-events: none;
		user-select: none;
		transform-origin: 70% 100%;
		animation: scene-settle 1100ms var(--ease-premium) backwards;
		opacity: 0;
		visibility: hidden;
		transition:
			opacity 700ms var(--ease-premium),
			visibility 0s linear 700ms,
			--paper-top var(--motion-sidebar) var(--ease-sidebar);
	}

	.window-scene.shown {
		opacity: 1;
		visibility: visible;
		transition:
			opacity 700ms var(--ease-premium),
			--paper-top var(--motion-sidebar) var(--ease-sidebar);
	}

	@keyframes scene-settle {
		from {
			transform: scale(1.03);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.window-scene,
		.window-scene.shown {
			animation: none;
			transition: none;
		}
	}


	/* The top strip, while the hidden sidebar shows its icons: the header
	   row runs across the window on the desk, as the open sidebar's first
	   row does, and the cards start under it. So the window's lights stand
	   on the desk above the rail, beside the main view's header.

	   Each card draws its paper and edge on a layer under its content
	   (`::before`) whose top is `--paper-top`: 0 normally, the header's
	   height in the strip. The length is registered (app.css), so the
	   paper's top, the views' paper and their corners ease there on the
	   sidebar's curve as it opens and closes, and the boxes of the cards
	   and the views never move.

	   It does not inherit, so it is set, and eased, on each element that
	   draws with it: the paper, the picture, the main view's slot and its
	   body. Eased on the container and inherited, it changed on every
	   element of the open view on every frame of ⌘B, and working out their
	   styles again took about 10ms a frame on a long chat. */
	.split-container.strip .pane-shell::before,
	.split-container.strip .window-scene,
	.split-container.strip .tab-slot[data-side="left"],
	.split-container.strip .tab-slot[data-side="left"] :global(.tab-body) {
		--paper-top: calc(var(--main-header-h) - 1px);
	}

	.pane-shell::before {
		content: "";
		position: absolute;
		top: calc(var(--paper-top) - 1px);
		right: -1px;
		bottom: -1px;
		left: -1px;
		border: inherit;
		border-color: var(--card-edge);
		/* design-ok: the paper takes the card's own corner */
		border-radius: inherit;
		background-color: var(--color-page);
		pointer-events: none;
		transition:
			opacity var(--motion-layout) var(--ease-premium),
			--paper-top var(--motion-sidebar) var(--ease-sidebar);
	}

	/* A page that fits its content draws its own, narrower paper
	   (TabContent), so the pane's paper goes clear and the desk shows
	   either side. */
	.pane-shell.fit::before {
		opacity: 0;
	}

	/* The card's edge at the seam is the side card's. */
	.split-enabled .left-pane::before {
		right: 0;
	}

	/* The picture keeps inside the paper's corners, which move with it. */
	.window-scene {
		top: var(--paper-top);
		/* design-ok: the card's corner inside its 1px edge; square with no top strip, where the card clips */
		border-radius: min(var(--paper-top), calc(var(--radius-lg) - 1px)) min(var(--paper-top), calc(var(--radius-lg) - 1px)) 0 0;
		overflow: hidden;
	}

	/* In the strip the main view's header stands on the desk: no paper
	   behind it, and the card's top edge in place of its own rule. Its
	   body takes the card's top corners, so a view's own paper keeps
	   inside them. */
	.split-container.strip .tab-slot[data-side="left"] :global(.action-toolbar) {
		border-bottom-color: transparent;
	}

	.in-motion .tab-slot[data-side="left"]:not([data-motion="leave"], .home) {
		background-color: transparent;
		background-image: linear-gradient(transparent var(--paper-top), var(--color-page) var(--paper-top));
	}

	/* A column view's paper is its body's, so it takes the body's rounded
	   top corners; a gradient on the whole tab would draw them square. */
	.tab-slot[data-side="left"] :global(.tab-content.column) {
		background-color: transparent;
	}

	.tab-slot[data-side="left"] :global(.tab-content.column > .tab-body) {
		background-color: var(--color-page);
	}

	.tab-slot[data-side="left"] :global(.tab-body) {
		/* design-ok: the card's corner inside its 1px edge; square with no top strip, where the card clips */
		border-radius: min(var(--paper-top), calc(var(--radius-lg) - 1px)) min(var(--paper-top), calc(var(--radius-lg) - 1px)) 0 0;
		transition: --paper-top var(--motion-sidebar) var(--ease-sidebar);
	}

	.split-enabled .tab-slot[data-side="left"] :global(.tab-body) {
		border-top-right-radius: 0;
	}

	/* The side card's strip, at its top, inside its border. */
	.side-strip {
		position: absolute;
		top: 0;
		right: 0;
		display: flex;
		flex-direction: column;
	}

	/* A pane that has closed leaves its border behind as a 1px sliver, so
	   it hides, but only once it has finished closing: fading it on the way
	   would show the desk through the card that is taking its place. */
	.pane-shell.collapsed {
		opacity: 0;
		pointer-events: none;
		transition:
			width var(--motion-layout) var(--ease-premium),
			opacity 0s linear var(--motion-layout);
	}

	/* Tab content slots: absolutely positioned inside their side's pane.
	   Their box is set inline (`slotBox`) and eases with the panes, so a
	   view that changes sides slides there. */
	.tab-slot {
		position: absolute;
		display: flex;
		bottom: 1px;
		border-radius: calc(var(--radius-lg) - 1px);
		flex-direction: column;
		overflow: hidden;
		transition:
			left var(--motion-layout) var(--ease-premium),
			top var(--motion-layout) var(--ease-premium),
			width var(--motion-layout) var(--ease-premium),
			--paper-top var(--motion-sidebar) var(--ease-sidebar);
	}

	/* A kept tab is hidden without `display: none`, which threw its layout
	   away, so showing it again rebuilt a whole chat transcript or page.
	   `content-visibility: hidden` skips its style, layout and paint while it
	   is hidden and keeps the result for when it shows; `visibility` keeps
	   its own box from painting over the visible tab, and `inert` keeps it
	   out of focus and out of what assistive technology reads.
	   Code that asks whether something in it is on screen uses
	   `checkVisibility()`, which knows about both. */
	.tab-slot[data-kept] {
		visibility: hidden;
		content-visibility: hidden;
		pointer-events: none;
	}

	.split-container.dragging .pane-shell,
	.split-container.dragging .tab-slot,
	.split-container.dragging .resize-handle,
	.split-container.settling .pane-shell,
	.split-container.settling .tab-slot {
		transition: none;
	}

	/* While a side opens or closes, the views that stay are opaque and sit
	   over the ones going, which fade and clip away beneath them. A new
	   chat stays clear, so the picture under it does not blink out. */
	.in-motion .tab-slot:not([data-motion="leave"], .home) {
		z-index: 1;
		background-color: var(--color-page);
	}

	.tab-slot[data-motion="leave"] {
		pointer-events: none;
		animation: slot-fade-out var(--motion-state) var(--ease-premium) forwards;
	}

	/* Going with its card: clipped at the card's moving edge. */
	.tab-slot[data-motion="leave"][data-clip][data-side="right"] {
		animation:
			slot-close-right var(--motion-layout) var(--ease-premium) forwards,
			slot-fade-out var(--motion-layout) var(--ease-premium) forwards;
	}

	.tab-slot[data-motion="leave"][data-clip][data-side="left"] {
		animation:
			slot-close-left var(--motion-layout) var(--ease-premium) forwards,
			slot-fade-out var(--motion-layout) var(--ease-premium) forwards;
	}

	/* Arriving in a pane that is already there: a short fade and drift in
	   from its own side. */
	.tab-slot[data-motion="enter"][data-side="right"] {
		animation: slot-drift-in-right var(--motion-enter) var(--ease-premium) both;
	}

	.tab-slot[data-motion="enter"][data-side="left"] {
		animation: slot-drift-in-left var(--motion-enter) var(--ease-premium) both;
	}

	/* Arriving with its card: revealed at the card's moving edge, the view
	   itself settling in just behind it. */
	.tab-slot[data-motion="enter"][data-clip][data-side="right"] {
		animation:
			slot-open-right var(--motion-layout) var(--ease-premium) both,
			slot-drift-in-right var(--motion-layout) var(--ease-premium) var(--motion-press) both;
	}

	.tab-slot[data-motion="enter"][data-clip][data-side="left"] {
		animation:
			slot-open-left var(--motion-layout) var(--ease-premium) both,
			slot-drift-in-left var(--motion-layout) var(--ease-premium) var(--motion-press) both;
	}

	@keyframes slot-open-right {
		from { clip-path: inset(0 0 0 100%); }
		to { clip-path: inset(0 0 0 0); }
	}

	@keyframes slot-open-left {
		from { clip-path: inset(0 100% 0 0); }
		to { clip-path: inset(0 0 0 0); }
	}

	@keyframes slot-close-right {
		from { clip-path: inset(0 0 0 0); }
		to { clip-path: inset(0 0 0 100%); }
	}

	@keyframes slot-close-left {
		from { clip-path: inset(0 0 0 0); }
		to { clip-path: inset(0 100% 0 0); }
	}

	@keyframes slot-drift-in-right {
		from { opacity: 0; translate: 12px 0; }
	}

	@keyframes slot-drift-in-left {
		from { opacity: 0; translate: -12px 0; }
	}

	@keyframes slot-fade-in {
		from { opacity: 0; }
	}

	@keyframes slot-fade-out {
		to { opacity: 0; }
	}

	.resize-handle {
		width: 0;
		cursor: col-resize;
		background: transparent;
		display: flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		transition: opacity var(--motion-layout) var(--ease-premium);
		position: relative;
		opacity: 0;
		pointer-events: none;
	}

	/* The handle has no width of its own: it sits on the line between the
	   panes and its hit area reaches into each. */
	/* z-index lifts the grip above the panes' own stacked content (the chat
	   composer), which otherwise paints over the pill's overhang. */
	.resize-handle.visible {
		z-index: 5;
		opacity: 1;
		pointer-events: auto;
		/* A touch drag moves the divider instead of scrolling the page. */
		touch-action: none;
	}

	/* The grab target reaches 4px into each pane, so the seam is easy to
	   find from either side. */
	.resize-handle.visible::after {
		content: "";
		position: absolute;
		top: 0;
		bottom: 0;
		left: -4px;
		right: -4px;
	}

	/* The grip: a pill centred on the seam, hidden until the pointer
	   finds the seam. It fades in and lengthens on approach and takes the
	   accent only while held. Same object as the sidebar seam's grip. */
	.resize-grip {
		display: none;
	}

	.resize-handle.visible .resize-grip {
		display: block;
		position: absolute;
		top: 50%;
		left: 50%;
		width: 4px;
		height: 32px;
		transform: translate(-50%, -50%);
		border-radius: var(--radius-full);
		background: var(--color-foreground-subtle);
		opacity: 0;
		pointer-events: none;
		z-index: 1;
		transition:
			opacity var(--motion-state) var(--ease-premium),
			height var(--motion-state) var(--ease-premium),
			background-color var(--motion-state) var(--ease-premium);
	}

	.resize-handle.visible:hover .resize-grip,
	.resize-handle.visible:focus-visible .resize-grip {
		opacity: 1;
		height: 40px;
	}

	/* Held: the accent says you have it. No easing — it follows the pointer. */
	.resize-handle.dragging .resize-grip {
		background: var(--color-primary);
		opacity: 1;
		height: 40px;
		transition: none;
	}

	/* Drag to Split Overlays - Always in DOM but hidden until drag starts */
	.drag-overlays {
		position: absolute;
		inset: 0;
		display: flex;
		z-index: var(--z-overlay);
		pointer-events: none;
		opacity: 0;
		visibility: hidden;
	}

	.drag-overlays.visible {
		opacity: 1;
		visibility: visible;
	}

	.drag-overlay {
		position: relative;
		flex: 1;
		display: flex;
		align-items: center;
		justify-content: center;
		pointer-events: none; /* Default: pass-through when hidden */
		transition: background-color var(--motion-hover-out) var(--ease-premium);
		background: transparent;
	}

	/* Only receive pointer events when parent is visible */
	.drag-overlays.visible .drag-overlay {
		pointer-events: auto;
	}

	/* A row is the browser's own drag, which the container follows itself:
	   the zones only draw, so the views under them still name the element
	   the row is over. */
	.drag-overlays.visible.rows .drag-overlay {
		pointer-events: none;
	}

	/* Each zone lies over its card, so its tint is the card's shape, square
	   at the seam as the cards are. With the side pane closed the side zone
	   is as wide as the pane will be, so the tint shows the split to come. */
	.drag-overlay.left {
		border-radius: var(--radius-lg) 0 0 var(--radius-lg);
	}

	.split-enabled .drag-overlay.left {
		flex: none;
		width: calc(100% - var(--right-width));
	}

	.drag-overlay.right {
		flex: none;
		width: var(--beside-width);
		border-radius: 0 var(--radius-lg) var(--radius-lg) 0;
	}

	.drag-overlay.active {
		background: var(--drop-tint);
		transition-duration: var(--motion-hover-in);
	}

	/* Without motion the cards and views change place at once, and views
	   only cross-fade. */
	@media (prefers-reduced-motion: reduce) {
		.pane-shell,
		.tab-slot,
		.resize-handle,
		.drag-overlay,
		.resize-handle.visible .resize-grip {
			transition: none;
		}

		.tab-slot[data-motion="enter"],
		.tab-slot[data-motion="enter"][data-clip][data-side] {
			animation: slot-fade-in var(--motion-state) linear both;
		}

		.tab-slot[data-motion="leave"],
		.tab-slot[data-motion="leave"][data-clip][data-side] {
			animation: slot-fade-out var(--motion-state) linear forwards;
		}
	}
</style>
