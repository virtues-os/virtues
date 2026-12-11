<script lang="ts">
	import { dndzone } from "svelte-dnd-action";
	import type { DndEvent } from "svelte-dnd-action";
	import {
		windowShellStore,
		SPLIT_GUTTER_PX,
		SIDE_PANE_PX,
		SIDE_PANE_MIN_PX,
		sidePaneWidthIn,
	} from "$lib/stores/window-shell.svelte";
	import ActionToolbar from "./ActionToolbar.svelte";
	import WindowTabBar from "./WindowTabBar.svelte";
	import SwipeNav from "./SwipeNav.svelte";
	import {
		dndManager,
		type DndTabItem,
		type ZoneId,
	} from "$lib/stores/dndManager.svelte";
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
	let leftDropItems = $state<DndTabItem[]>([]);
	const leftZoneId: ZoneId = { type: "split-overlay", paneId: "left" };

	/** Within this many pixels of the side pane's usual width, the divider settles on it. */
	const SNAP_PX = 12;
	// The main view and the side pane are two cards that meet at one hairline.
	// The resize handle sits on it and its hit area reaches a few px into each.
	const GUTTER_PX = SPLIT_GUTTER_PX;

	// Whether the side pane shows
	const isSplitEnabled = $derived(windowShellStore.isSplit);

	// Track isDragging reactively via direct session access
	// Public session property enables Svelte 5 fine-grained reactivity
	const isDragging = $derived(dndManager.session !== null);
	// The pane the dragged tab is in. Its own pane takes no drop: the move
	// would change nothing.
	const dragFromPane = $derived(dndManager.session?.sourceZone.paneId ?? null);
	// Over a chat composer the tab is mentioned there instead
	// (`MENTION_DROP_ATTR`), so neither half takes it.
	const overComposer = $derived(dndManager.mentionTarget !== null);
	const leftTakesDrop = $derived(isDragging && !overComposer && isSplitEnabled && dragFromPane === "right");

	// Over the main view, the dragged tab straightens to say it will be taken.
	$effect(() => {
		dndManager.setOverPane(leftDropItems.length > 0);
	});

	const mainTab = $derived(windowShellStore.main);
	const leftPaneActiveTabId = $derived(mainTab?.id ?? null);
	const rightPaneActiveTabId = $derived(isSplitEnabled ? (windowShellStore.sideTab?.id ?? null) : null);

	// What each pane's card shows under its view. Read from stores rather
	// than with `:has()` on the container, which re-matched whenever a tab
	// switch changed `data-active` and so restyled the whole split.
	const NEW_CHAT_LEFT = "new-chat-left";
	const leftShownId = $derived(leftPaneActiveTabId ?? NEW_CHAT_LEFT);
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
		[leftPaneActiveTabId, rightPaneActiveTabId].filter((id): id is string => !!id),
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
	// Both cards are always drawn. With the side pane closed its card is zero
	// wide, so opening it is the card growing out of the window's edge as the
	// gutter opens, and closing is the reverse: the gutter shuts and one card
	// is left. Everything moves on --motion-layout, the header's strip
	// included.
	//
	// A view that appears with its pane is revealed with its card's edge; a
	// view that goes with its pane is clipped away with it. When the side
	// that stays is the right one, the right card grows over the whole window
	// and the panes swap back, unseen, once it has.
	// ---------------------------------------------------------------------

	type Side = "left" | "right";
	/** The side card's width (a CSS length) and the gap before it (px). The
	 *  main card takes the rest. */
	type Frame = { right: string; gutter: number };
	type Leaving = { id: string; side: Side; frame: Frame; clip: boolean };
	type Entering = { side: Side; clip: boolean };
	type Motion = {
		leaving: Leaving[];
		entering: Map<string, Entering>;
		/** The tab that keeps the window when the right side survives. */
		survivor: string | null;
	};

	const WHOLE: Frame = { right: "0px", gutter: 0 };
	const RIGHT_WHOLE: Frame = { right: "100%", gutter: 0 };
	/** How much of the window the side card has: none, its own width, or all of it. */
	const reach = (f: Frame) => (f.right === "0px" ? 0 : f.right === "100%" ? 2 : 1);

	let motion = $state<Motion | null>(null);
	/** One frame with transitions off, for the unseen swap back. */
	let settling = $state(false);
	let motionTimer: ReturnType<typeof setTimeout> | undefined;

	const storeFrame = $derived<Frame>(
		isSplitEnabled ? { right: `${sidePx}px`, gutter: GUTTER_PX } : WHOLE,
	);
	const frame = $derived<Frame>(motion?.survivor ? RIGHT_WHOLE : storeFrame);

	function sideOf(tabId: string): Side {
		if (motion?.survivor === tabId) return "right";
		return isSplitEnabled && windowShellStore.findTabPane(tabId) === "right"
			? "right"
			: "left";
	}

	/**
	 * A view's box inside its card, inside the card's 1px border on both
	 * sides. A side view starts under the strip.
	 */
	function slotBox(side: Side, f: Frame): { left: string; width: string; top: string } {
		if (side === "left") {
			return { left: "1px", width: `calc(100% - ${f.right} - ${f.gutter + 2}px)`, top: "1px" };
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
		if (!containerRef) return 300;
		const raw = getComputedStyle(containerRef).getPropertyValue("--motion-layout");
		return parseFloat(raw) || 300;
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
		if (leftPaneActiveTabId) visible.set(leftPaneActiveTabId, "left");
		if (rightPaneActiveTabId) visible.set(rightPaneActiveTabId, "right");
		const next: Arrangement = {
			split: isSplitEnabled,
			frame: storeFrame,
			visible,
			panes: new Map(allTabs.map((t) => [t.id, windowShellStore.findTabPane(t.id)])),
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
		if (!isSplitEnabled || e.button !== 0) return;
		e.preventDefault();
		isResizing = true;
		windowShellStore.paneResizing = true;
		try {
			(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		} catch {
			// Synthetic or already-captured pointers: the move handler still
			// follows while the pointer is over the handle.
		}
	}

	function handleDividerMove(e: PointerEvent) {
		if (!isResizing || !containerRef || !isSplitEnabled) return;
		// No button held means the release went somewhere the handle never
		// heard about, such as another app after ⌘-Tab. End the drag here.
		if (e.buttons === 0) {
			stopResize();
			return;
		}

		const rect = containerRef.getBoundingClientRect();
		setSideWidth(rect.right - e.clientX - GUTTER_PX / 2);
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
		windowShellStore.paneResizing = false;
	}

	// The split can close mid-drag (the browser's Back, for one), and then the
	// handle stops taking pointer events before its release arrives.
	$effect(() => {
		if (!isSplitEnabled) stopResize();
	});

	/**
	 * Size the side pane to `px`, between SIDE_PANE_MIN_PX and the room the
	 * main view leaves it, settling on its usual width when it comes within
	 * SNAP_PX of it.
	 */
	function setSideWidth(px: number) {
		let next = Math.max(SIDE_PANE_MIN_PX, Math.min(maxSidePx, px));
		if (Math.abs(next - SIDE_PANE_PX) < SNAP_PX) next = SIDE_PANE_PX;
		windowShellStore.setPaneWidth(next);
	}

	function handleDividerKey(e: KeyboardEvent) {
		if (!isSplitEnabled) return;
		const step = e.shiftKey ? 40 : 8;
		if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
			e.preventDefault();
			setSideWidth(sidePx + (e.key === "ArrowLeft" ? step : -step));
		} else if (e.key === "Home") {
			e.preventDefault();
			windowShellStore.setPaneWidth(SIDE_PANE_PX);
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

	function handlePaneClick(paneId: "left" | "right") {
		if (!isSplitEnabled) return;
		windowShellStore.setActivePane(paneId);
	}

	// svelte-dnd-action handlers delegated to centralized dndManager
	function handleLeftDndConsider(e: CustomEvent<DndEvent<DndTabItem>>) {
		// Pass current items as originalItems (overlays don't initiate drags but receive DRAG_STARTED broadcasts)
		dndManager.handleConsider(
			e,
			leftZoneId,
			(items) => {
				leftDropItems = items;
			},
			leftDropItems,
		);
	}

	async function handleLeftDndFinalize(e: CustomEvent<DndEvent<DndTabItem>>) {
		await dndManager.handleFinalize(e, leftZoneId, (items) => {
			leftDropItems = items;
		});
		leftDropItems = [];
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
	class:split-enabled={isSplitEnabled}
	class:in-motion={motion !== null}
	class:settling
	style:--right-width={frame.right}
	style:--gutter-width="{frame.gutter}px"
>
	<!-- The drop zone over the main view, always mounted so svelte-dnd-action
	     registers it before a drag starts. It takes a side tab, which becomes
	     the main item, and tints the shape of the main card while one is over
	     it. The zone renders no children: svelte-dnd-action treats a zone's
	     children as its items. -->
	<div class="drag-overlays" class:visible={isDragging}>
		<div
			class="drag-overlay left"
			class:active={leftDropItems.length > 0}
			role="presentation"
			use:dndzone={{
				items: leftDropItems,
				type: "tab",
				flipDurationMs: 0,
				dragDisabled: true,
				dropFromOthersDisabled: !leftTakesDrop,
				dropAnimationDisabled: true,
				dropTargetStyle: {},
			}}
			onconsider={handleLeftDndConsider}
			onfinalize={handleLeftDndFinalize}
		></div>
	</div>

	<!-- The main view's card and a click zone. The views are the slots
	     below; the card draws only the picture under a new chat. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions -->
	<div
		class="pane-shell left-pane"
		class:fit={fits(leftShownId)}
		class:active={!isSplitEnabled || windowShellStore.focus === "main"}
		class:collapsed={frame.right === "100%"}
		style:width="calc(100% - {frame.right} - {frame.gutter}px)"
		onclick={() => handlePaneClick("left")}
		onkeydown={(e) => e.key === "Enter" && handlePaneClick("left")}
		role="region"
		tabindex="0"
		aria-label="Main view"
	>
		<!-- Kept mounted, so a new chat does not load the picture again: it
		     fades in when the main view becomes a new chat and out when the
		     chat begins or another item takes its place. onScene measures
		     words on it by this class. -->
		<div class="window-scene" class:shown={homeShown.has(leftShownId)} aria-hidden="true">
			<Background position="70% 100%" />
		</div>
	</div>

	<!-- Resize Handle (only interactive in split mode) -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions -->
	<div
		class="resize-handle"
		class:dragging={isResizing}
		class:visible={isSplitEnabled}
		onpointerdown={handleDividerDown}
		onpointermove={handleDividerMove}
		onpointerup={handleDividerUp}
		onpointercancel={() => isResizing && stopResize()}
		onlostpointercapture={() => isResizing && stopResize()}
		ondblclick={() => isSplitEnabled && windowShellStore.setPaneWidth(SIDE_PANE_PX)}
		onkeydown={handleDividerKey}
		role="separator"
		aria-orientation="vertical"
		aria-label="Resize the side pane. Double-click to reset its width"
		aria-valuenow={isSplitEnabled ? Math.round(sidePx) : undefined}
		aria-valuemin={SIDE_PANE_MIN_PX}
		aria-valuemax={Number.isFinite(maxSidePx) ? Math.round(maxSidePx) : undefined}
		tabindex={isSplitEnabled ? 0 : -1}
	><span class="resize-grip" aria-hidden="true"></span></div>

	<!-- The side pane's card and a click zone, as the main view's. Zero wide
	     while the pane is closed. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions -->
	<div
		class="pane-shell right-pane"
		class:fit={fits(rightPaneActiveTabId)}
		class:active={isSplitEnabled && windowShellStore.focus === "side"}
		class:collapsed={frame.right === "0px"}
		style:width={frame.right}
		onclick={() => handlePaneClick("right")}
		onkeydown={(e) => e.key === "Enter" && handlePaneClick("right")}
		role="region"
		tabindex={isSplitEnabled ? 0 : -1}
		aria-label="Side pane"
		aria-hidden={!isSplitEnabled}
	>
		<!-- The strip keeps the pane's own width and is anchored to the
		     window's edge, so the card's moving edge reveals it as the pane
		     opens and covers it as the pane closes. It stays for the close. -->
		{#if isSplitEnabled || motion}
			<div class="side-strip" style:width="{sidePx - 2}px">
				<WindowTabBar clear={fits(rightPaneActiveTabId)} />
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
		{@const paneId = windowShellStore.findTabPane(tab.id) ?? "left"}
		{@const isActive =
			tab.id ===
			(paneId === "left" ? leftPaneActiveTabId : rightPaneActiveTabId)}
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
			onpointerdown={() => isSplitEnabled && handlePaneClick(paneId)}
			onfocusin={() => isActive && isSplitEnabled && handlePaneClick(paneId)}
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
			id: NEW_CHAT_LEFT,
			type: "chat",
			label: "New Chat",
			route: "/chat",
			history: ["/chat"],
			historyIndex: 0,
			createdAt: Date.now(),
		} satisfies Tab}
		<div
			class="tab-slot"
			class:home={homeShown.has(NEW_CHAT_LEFT)}
			data-side="left"
			data-active=""
			style:left={box.left}
			style:width={box.width}
			style:top={box.top}
			onpointerdown={() => isSplitEnabled && handlePaneClick("left")}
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
	   hairline. The focused pane is told by its active tab, not by its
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
		background-color: var(--color-page);
		border: 1px solid var(--card-edge);
		border-radius: var(--radius-lg);
		transition:
			width var(--motion-layout) var(--ease-premium),
			background-color var(--motion-layout) var(--ease-premium),
			border-color var(--motion-layout) var(--ease-premium);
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
			visibility 0s linear 700ms;
	}

	.window-scene.shown {
		opacity: 1;
		visibility: visible;
		transition: opacity 700ms var(--ease-premium);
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

	/* A page that fits its content draws its own, narrower paper
	   (TabContent), so the pane's paper goes clear and the desk shows
	   either side. */
	.pane-shell.fit {
		background-color: transparent;
		background-image: none;
		border-color: transparent;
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
			width var(--motion-layout) var(--ease-premium);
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
		width: var(--gutter-width, 0px);
		cursor: col-resize;
		background: transparent;
		display: flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		transition:
			width var(--motion-layout) var(--ease-premium),
			opacity var(--motion-layout) var(--ease-premium);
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

	/* The grip: a pill centred in the gutter, hidden until the pointer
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
		transition: background-color var(--motion-state) var(--ease-premium);
		background: transparent;
	}

	/* Only receive pointer events when parent is visible */
	.drag-overlays.visible .drag-overlay {
		pointer-events: auto;
	}

	/* The zone lies over the main card, so its tint is the card's shape. */
	.split-enabled .drag-overlay.left {
		flex: none;
		width: calc(100% - var(--right-width) - var(--gutter-width));
	}

	.drag-overlay.active {
		background: color-mix(in srgb, var(--color-primary) 15%, transparent);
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
