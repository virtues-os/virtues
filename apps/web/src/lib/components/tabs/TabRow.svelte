<script lang="ts" module>
	import type { Tab } from "$lib/tabs/types";

	/** One tab of a row. */
	export interface RowTab {
		/** The row's own id for it: a side tab's id, or a strip tab's. */
		id: string;
		/** What the tab shows. Its title, icon and marks come from it. */
		tab: Tab;
		/**
		 * `flex` tabs share the row equally. `icon` shows the icon alone (a
		 * compact side tab, a door).
		 */
		size?: "flex" | "icon";
		/** Whether the tab has a ×. */
		closable?: boolean;
		/** A name in place of the thing's own, as a door's. */
		title?: string;
		/** An icon in place of the thing's own, as a door's. */
		glyph?: string;
		/** A mark on the icon's corner without a count, as the Inbox's dot. */
		dot?: boolean;
	}

	// The tab you are on in tabs on top is drawn in `--tab-paper`. As a
	// registered color it can fade, and the tab's feet, which draw it in a
	// gradient, fade with it (the joined tab's paint effect below).
	if (typeof CSS !== "undefined" && "registerProperty" in CSS) {
		try {
			CSS.registerProperty({ name: "--tab-paper", syntax: "<color>", inherits: true, initialValue: "transparent" });
		} catch {
			// Registered already: a hot reload runs this again.
		}
	}
</script>

<script lang="ts">
	/**
	 * A row of tabs: the side pane's (WindowTabBar) and the strip across the
	 * window's top row (TabStrip). Each strip says what its tabs are and what
	 * clicking, closing and the menu do; the row draws them, opens and closes
	 * them, shrinks them, carries the hover card and the marks, renames, and
	 * hands drags to dndManager.
	 */
	import { fadeWhenClipped } from "$lib/actions/fadeWhenClipped";
	import { flip } from "$lib/utils/transitions";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import { onMount, untrack } from "svelte";
	import { dndzone } from "svelte-dnd-action";
	import type { DndEvent } from "svelte-dnd-action";
	import Icon from "$lib/components/Icon.svelte";
	import Favicon from "$lib/components/Favicon.svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { dndManager, type DndTabItem, type ZoneId } from "$lib/stores/dndManager.svelte";
	import { contextMenu } from "$lib/stores/contextMenu.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { identityOf, ownedRef, renameRef } from "$lib/refs/identity.svelte";
	import { accentCss } from "$lib/sidebar/pin-colors";
	import { isEmoji } from "$lib/utils/iconHelpers";
	import { tabGlyph } from "$lib/tabs/tabGlyph";
	import { chatActivity } from "$lib/stores/chatActivity.svelte";
	import { webPageId, webPages } from "$lib/stores/webPages.svelte";
	import { tabTint } from "$lib/tabs/pageTint";
	import { routeToEntityId } from "$lib/utils/urlUtils";
	import ThinkingMark from "$lib/components/ThinkingMark.svelte";
	import TabHoverCard, { type TabCardAction } from "./TabHoverCard.svelte";
	import { cubicBezier, easePremium, motionMs, tokenString } from "$lib/utils/motion";

	let {
		items,
		activeId,
		zone,
		label,
		activeInPane = true,
		compact = false,
		renamable = false,
		dragDisabled = false,
		takesDrops = true,
		fadeEdges = false,
		joined = false,
		onselect,
		onclose,
		onmenu,
		cardActions = () => [],
	}: {
		items: RowTab[];
		activeId: string | null;
		/** The drag zone, which dndManager reads to know what a drop means. */
		zone: ZoneId;
		/** The row's name for assistive tech. */
		label: string;
		/** False dims the selected tab: its pane is not the one you are in. */
		activeInPane?: boolean;
		/** A crowded row: the tabs you are not on show only their icon. */
		compact?: boolean;
		/** A double-click renames the thing, when it has a name of its own. */
		renamable?: boolean;
		dragDisabled?: boolean;
		/** Whether a tab from another row can be dropped here. */
		takesDrops?: boolean;
		/** A row that scrolls fades out at the edge it can scroll toward. */
		fadeEdges?: boolean;
		/**
		 * The row stands on the card under it (tabs on top), and the tab you
		 * are on joins that card: it takes the card's paper, or its web
		 * page's own color, in place of the glass.
		 */
		joined?: boolean;
		onselect: (id: string) => void;
		onclose?: (id: string) => void;
		onmenu?: (e: MouseEvent, id: string) => void;
		/**
		 * The hover card's actions. `rename` is given when the tab can be
		 * renamed in place; the strip puts it where it wants it.
		 */
		cardActions?: (id: string, rename: (() => void) | null) => TabCardAction[];
	} = $props();

	type RowItem = DndTabItem & { row: RowTab };

	const FLIP_DURATION_MS = 150;

	/**
	 * A tab shows its thing as it is now (refs/identity): a chat, page or
	 * project's own name, icon and color from the stores, with the tab's
	 * stamped label and icon only as what was last known — the first frame
	 * after a restore, or a route with no record behind it.
	 */
	function tabLook(tab: Tab) {
		return identityOf(tab.route, { title: tab.label, icon: null, color: null });
	}

	function titleOf(row: RowTab): string {
		return row.title ?? tabLook(row.tab).title;
	}

	// Rename state
	let renamingId = $state<string | null>(null);
	let renameValue = $state("");

	// DnD items state - we need mutable state for svelte-dnd-action
	let dndItems = $state<RowItem[]>([]);

	/**
	 * The row's items, reusing the one already there for a tab whose fields
	 * have not changed. A new object for every tab made each one re-render,
	 * and svelte-dnd-action take off and put back the listeners on every
	 * one, whenever any tab changed.
	 */
	function buildDndItems(): RowItem[] {
		const before = new Map(untrack(() => dndItems).map((item) => [item.id, item]));
		return items.map((row) => {
			const tab = row.tab;
			const label = titleOf(row);
			const kept = before.get(row.id);
			if (
				kept &&
				kept.tab === tab &&
				kept.url === tab.route &&
				kept.label === label &&
				kept.icon === tab.icon &&
				kept.source === zone &&
				kept.row.size === row.size &&
				kept.row.closable === row.closable &&
				kept.row.glyph === row.glyph &&
				kept.row.dot === row.dot
			) {
				return kept;
			}
			return { id: row.id, url: tab.route, label, icon: tab.icon, source: zone, tab, row };
		});
	}

	// Sync DnD items when tabs change. Not while a tab is in the air: the
	// library's placeholder lives in this list, and a chat naming itself mid
	// drag would wipe it. The drop rebuilds the list anyway.
	$effect(() => {
		const next = buildDndItems();
		if (untrack(() => dndManager.session)) return;
		dndItems = next;
	});

	function handleClose(e: MouseEvent, id: string) {
		e.stopPropagation();
		onclose?.(id);
	}

	function handleMiddleClick(e: MouseEvent, row: RowTab) {
		if (e.button === 1 && row.closable) {
			e.preventDefault();
			onclose?.(row.id);
		}
	}

	function canRename(row: RowTab): boolean {
		return renamable && row.size !== "icon" && !row.title && !!ownedRef(row.tab.route ?? "");
	}

	function startRename(row: RowTab) {
		renamingId = row.id;
		renameValue = tabLook(row.tab).title;
	}

	/**
	 * Commit a tab rename — to the thing, through the one rename path
	 * (refs/identity), so the sidebar and every other tab on it move
	 * together. The tab shows the new name at once because the stores do.
	 */
	function handleRenameSubmit() {
		if (!renamingId || !renameValue.trim()) {
			handleRenameCancel();
			return;
		}
		const newLabel = renameValue.trim();
		const row = items.find((r) => r.id === renamingId);
		renamingId = null;
		renameValue = "";
		if (!row?.tab.route || !ownedRef(row.tab.route)) return;
		if (newLabel === tabLook(row.tab).title) return;
		void renameRef(row.tab.route, newLabel);
	}

	function handleRenameCancel() {
		renamingId = null;
		renameValue = "";
	}

	function handleRenameKeydown(e: KeyboardEvent) {
		if (e.key === "Enter") {
			e.preventDefault();
			handleRenameSubmit();
		} else if (e.key === "Escape") {
			e.preventDefault();
			handleRenameCancel();
		}
	}

	// A double-click renames the thing, when the thing has a name of its own.
	function handleDoubleClick(e: MouseEvent, row: RowTab) {
		e.preventDefault();
		if (canRename(row)) startRename(row);
	}

	// `autofocus` only applies on page load, so a field mounted later has to
	// be focused by hand. Selecting the title lets you type over it.
	function focusAndSelect(node: HTMLInputElement) {
		node.focus();
		node.select();
	}

	/** `--ease-in-out-quad`. */
	const easeInOut = cubicBezier(0.45, 0, 0.55, 1);

	/** Progress `p` re-mapped onto the stretch [from, to], eased. */
	function phase(p: number, from: number, to: number, ease = easePremium): number {
		return ease(Math.min(1, Math.max(0, (p - from) / (to - from))));
	}

	/**
	 * A tab's box at its full size, for the open and close to run between:
	 * its width, its padding, and the row gap on the side it takes (the
	 * first tab has none before it, so it takes the one after).
	 */
	function tabBox(node: HTMLElement) {
		const style = getComputedStyle(node);
		return {
			width: node.getBoundingClientRect().width,
			padLeft: parseFloat(style.paddingLeft),
			padRight: parseFloat(style.paddingRight),
			gap: parseFloat(getComputedStyle(node.parentElement!).columnGap) || 0,
			side: node.previousElementSibling ? "left" : "right",
		};
	}

	/** The box at `size` of its full width (0..1). */
	function boxCss(box: ReturnType<typeof tabBox>, size: number): string {
		return (
			`max-width: ${size * box.width}px; padding-left: ${size * box.padLeft}px; ` +
			`padding-right: ${size * box.padRight}px; margin-${box.side}: ${(size - 1) * box.gap}px;`
		);
	}

	/**
	 * Opening and closing are one motion run both ways, on the scale's
	 * layout timing (300ms on --ease-premium), in two beats that overlap a
	 * little, so one hands off to the other. Opening: the space opens first, so the tabs to the right
	 * and the + glide aside, then the tab rises one radius out of the card
	 * and fades in. The active tab is the card's color, so it reads as the
	 * page lifting into a tab. Closing: the tab sinks back toward the card
	 * and fades, then the space closes and its neighbours glide in. Nothing
	 * is squeezed while it can be seen: the tab is invisible before its box
	 * gets narrow, and the box is full size before it becomes visible.
	 */
	const TAB_MOTION_MS = motionMs("--motion-layout", 300);
	/** Tabs still opening, which the row waits for before scrolling to one. */
	const unfolding = new WeakSet<Element>();
	/**
	 * Instant while a tab is in the air: the drag library adds and removes
	 * its placeholder as the pointer crosses zones, and it measures the
	 * row as it goes.
	 */
	const tabMotionMs = () => (reducedMotion() || dndManager.session ? 0 : TAB_MOTION_MS);
	const RISE_PX = 8;
	const SINK_PX = 4;

	function unfold(node: HTMLElement) {
		const box = tabBox(node);
		unfolding.add(node);
		node.addEventListener("introend", () => unfolding.delete(node), { once: true });
		return {
			duration: tabMotionMs(),
			css: (t: number) => {
				// The fade is shorter than the rise: half see-through, the
				// tab showed the card's top edge through it.
				const size = phase(t, 0, 0.55);
				const show = phase(t, 0.3, 0.75, easeInOut);
				const rise = phase(t, 0.3, 1);
				return (
					boxCss(box, size) +
					` min-width: 0; overflow: ${t < 0.3 ? "hidden" : "visible"};` +
					` opacity: ${show}; translate: 0 ${(1 - rise) * RISE_PX}px;`
				);
			},
		};
	}

	/** Every way to close a tab ends here: it runs when the tab leaves the list. */
	function foldAway(node: HTMLElement) {
		// For a list with animate:, Svelte takes a leaving item out of the
		// flow (position: absolute) just before this runs, so the others can
		// slide over it. The tab closes its own space instead, so it goes
		// back in the flow.
		if (node.style.position === "absolute") {
			node.style.position = "";
			node.style.width = "";
			node.style.height = "";
			node.style.transform = "";
		}
		node.classList.add("closing");
		const box = tabBox(node);
		return {
			duration: tabMotionMs(),
			css: (t: number) => {
				// Svelte runs an outro from t = 1 down to 0.
				const p = 1 - t;
				// The fade eases in and out: --ease-premium front-loads it, and
				// a third of the tab vanished in the first frame or two. The
				// space starts closing as the fade ends, so no frame holds
				// an invisible tab at full width.
				const hide = phase(p, 0, 0.4, easeInOut);
				const size = 1 - phase(p, 0.2, 1);
				return (
					boxCss(box, size) +
					` min-width: 0; overflow: ${p > 0.35 ? "hidden" : "visible"};` +
					` opacity: ${1 - hide}; translate: 0 ${hide * SINK_PX}px;`
				);
			},
		};
	}

	/**
	 * svelte-dnd-action maps each child element to an item by its index,
	 * and it last counted while the closed tab was still folding in the
	 * row, so every tab after it was one off. A fresh list makes the
	 * library count again.
	 */
	function recountAfterFold() {
		if (!dndManager.session) dndItems = [...dndItems];
	}

	/**
	 * A row that scrolls brings the tab you switch to into view (a link
	 * that opens an existing tab), as a browser's does, clear of the
	 * row's edges (its scroll-padding). A tab that is still opening
	 * is 0px wide, so the row waits for it to finish opening first.
	 */
	let scroller = $state<HTMLElement | null>(null);

	/**
	 * When the page on the tab you are on changes its color, or loses it,
	 * the joined tab fades from the old paper to the new one over the time
	 * the header under it takes (ActionToolbar). Switching tabs changes it
	 * at once, as a browser does, so only a change on the same tab fades.
	 */
	let painted: { id: string; paper: string } | null = null;
	$effect(() => {
		if (!joined) return;
		const id = activeId;
		const row = items.find((r) => r.id === id);
		// Read for the dependency: a new color, or a page with none.
		void (row && webPages.colorOf(row.tab.route));
		untrack(() => {
			const el = id ? scroller?.querySelector<HTMLElement>(`[data-tab-id="${CSS.escape(id)}"]`) : null;
			if (!el || !id) {
				painted = null;
				return;
			}
			const paper = getComputedStyle(el).getPropertyValue("--tab-paper").trim();
			if (painted?.id === id && painted.paper !== paper && !reducedMotion()) {
				el.animate(
					{ "--tab-paper": [painted.paper, paper] } as PropertyIndexedKeyframes,
					{ duration: motionMs("--motion-layout", 300), easing: tokenString("--ease-premium", "ease-out") },
				);
			}
			painted = { id, paper };
		});
	});

	/** Whether the row can scroll toward its start or its end (`fadeEdges`). */
	let canScrollBack = $state(false);
	let canScrollOn = $state(false);
	function measureScroll() {
		const el = scroller;
		if (!el) return;
		canScrollBack = el.scrollLeft > 1;
		canScrollOn = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
	}
	$effect(() => {
		const el = scroller;
		if (!el || !fadeEdges) return;
		void items.length;
		measureScroll();
		const watch = new ResizeObserver(measureScroll);
		watch.observe(el);
		el.addEventListener('scroll', measureScroll, { passive: true });
		return () => {
			watch.disconnect();
			el.removeEventListener('scroll', measureScroll);
		};
	});
	$effect(() => {
		const id = activeId;
		if (!scroller || !id) return;
		requestAnimationFrame(() => {
			const el = scroller?.querySelector<HTMLElement>(`[data-tab-id="${CSS.escape(id)}"]`);
			if (!el) return;
			const reveal = () =>
				el.scrollIntoView({ block: "nearest", inline: "nearest", behavior: reducedMotion() ? "auto" : "smooth" });
			if (unfolding.has(el)) el.addEventListener("introend", reveal, { once: true });
			else reveal();
		});
	});

	/** Whether the web page a tab shows is loading, for the ring in its icon's place. */
	function webLoading(tab: Tab): boolean {
		return tab.type === "web" && !!webPages.get(webPageId(tab.route))?.loading;
	}

	/** The icon of the web page a tab shows, once the page has loaded one. */
	function webIcon(tab: Tab): string | null {
		return tab.type === "web" ? webPages.iconOf(tab.route) : null;
	}

	/** The chat a tab shows, for its spinner and unread dot. */
	function chatOf(tab: Tab): string | null {
		return tab.type === "chat" ? routeToEntityId(tab.route) : null;
	}

	/**
	 * The card under a tab (TabHoverCard): the whole title and the tab's
	 * actions. It waits CARD_DELAY_MS so passing along the row shows
	 * nothing. Once one has shown, the next tab's opens at once, as the
	 * tooltip does. Leaving the tab gives you CARD_GRACE_MS to reach the card.
	 */
	const CARD_DELAY_MS = 700;
	const CARD_GRACE_MS = 150;
	let cardId = $state<string | null>(null);
	let cardAnchor = $state<HTMLElement | null>(null);
	let cardTimer: ReturnType<typeof setTimeout> | undefined;

	function armCard(e: PointerEvent, id: string) {
		if (e.pointerType === "touch" || mobileLayout.isMobile) return;
		if (dndManager.session || renamingId || contextMenu.visible) return;
		const node = e.currentTarget as HTMLElement;
		clearTimeout(cardTimer);
		const open = () => {
			cardId = id;
			cardAnchor = node;
		};
		if (cardId) open();
		else cardTimer = setTimeout(open, CARD_DELAY_MS);
	}

	function leaveCard() {
		clearTimeout(cardTimer);
		cardTimer = setTimeout(closeCard, cardId ? CARD_GRACE_MS : 0);
	}

	function keepCard() {
		clearTimeout(cardTimer);
	}

	function closeCard() {
		clearTimeout(cardTimer);
		cardTimer = undefined;
		cardId = null;
		cardAnchor = null;
	}

	// A drag, a rename, a menu, or the tab closing takes the card away.
	$effect(() => {
		if (dndManager.session || renamingId || contextMenu.visible) closeCard();
	});
	$effect(() => {
		if (cardId && !items.some((r) => r.id === cardId)) closeCard();
	});
	onMount(() => () => clearTimeout(cardTimer));

	const cardRow = $derived(cardId ? items.find((r) => r.id === cardId) : undefined);
	/**
	 * A tab with fewer than three things to do gets no card: its title
	 * already fits (an empty new chat), and one or two buttons under it
	 * look unfinished.
	 */
	const cardActionList = $derived.by(() => {
		const row = cardRow;
		if (!row) return [];
		const rename = canRename(row) ? () => startRename(row) : null;
		return cardActions(row.id, rename).map((a) => ({
			...a,
			run: () => {
				closeCard();
				a.run();
			},
		}));
	});

	// svelte-dnd-action handlers - delegate to centralized dndManager
	function handleDndConsider(e: CustomEvent<DndEvent<RowItem>>) {
		// Pass current dndItems as originalItems - svelte-dnd-action modifies the array
		// before firing consider, so we need the pre-modified version to find the dragged item
		dndManager.handleConsider(
			e,
			zone,
			(next) => {
				dndItems = next;
			},
			dndItems,
		);
	}

	async function handleDndFinalize(e: CustomEvent<DndEvent<RowItem>>) {
		await dndManager.handleFinalize(e, zone, (next) => {
			dndItems = next;
		});
		// The library took the tab out of this row's list while it was
		// dragged. A drop that changed nothing leaves the store as it was, so
		// rebuild from the store or the tab stays missing from the row.
		dndItems = buildDndItems();
	}

	/** The dragged copy of a tab, lifted off the row (styles below). */
	function liftDraggedTab(el: HTMLElement | undefined) {
		el?.classList.add("tab-lifted");
	}
</script>

<div
	data-tauri-drag-region
	class="tabs-scroll"
	class:compact
	class:fade-back={fadeEdges && canScrollBack}
	class:fade-on={fadeEdges && canScrollOn}
	class:joined
	bind:this={scroller}
	role="tablist"
	aria-label={label}
	tabindex="0"
	use:dndzone={{
		items: dndItems,
		type: "tab",
		flipDurationMs: FLIP_DURATION_MS,
		dropTargetStyle: {},
		dragDisabled: dragDisabled || renamingId !== null,
		dropFromOthersDisabled: !takesDrops,
		// The dragged tab keeps its own shape. Morphing copies the
		// styles of the hidden placeholder it is over, which left only
		// the label showing.
		morphDisabled: true,
		transformDraggedElement: liftDraggedTab,
	}}
	onconsider={handleDndConsider}
	onfinalize={handleDndFinalize}
>
	{#each dndItems as item (item.id)}
		{@const row = item.row}
		{@const tab = item.tab}
		{@const identity = tabLook(tab)}
		{@const glyph = row.glyph ?? tabGlyph(tab)}
		{@const chatId = chatOf(tab)}
		{@const title = titleOf(row)}
		{@const tint = joined ? tabTint(tab.route) : null}
		<div
			class="tab"
			class:active={row.id === activeId}
			class:lq={row.id === activeId && !joined}
			class:tinted={!!tint && row.id === activeId}
			class:edged={!!tint?.edge}
			class:only={dndItems.length === 1}
			class:active-in-active-pane={row.id === activeId && activeInPane}
			class:pinned={row.size === "icon"}
			class:renaming={row.id === renamingId}
			data-tab-id={row.id}
			style:--tint-paper={tint?.paper}
			style:--tint-ink={tint?.ink}
			style:--tint-muted={tint?.muted}
			style:--tint-hover={tint?.hover}
			style:--tint-press={tint?.press}
			data-tip={row.size === "icon" && row.title ? title : undefined}
			animate:flip={{ duration: FLIP_DURATION_MS }}
			in:unfold
			out:foldAway
			onoutroend={recountAfterFold}
			onclick={() => row.id !== renamingId && onselect(row.id)}
			onpointerenter={(e) => armCard(e, row.id)}
			onpointerleave={leaveCard}
			onpointerdown={closeCard}
			ondblclick={(e) => handleDoubleClick(e, row)}
			onauxclick={(e) => handleMiddleClick(e, row)}
			oncontextmenu={(e) => {
				e.preventDefault();
				onmenu?.(e, row.id);
			}}
			onkeydown={(e) => e.key === "Enter" && row.id !== renamingId && onselect(row.id)}
			role="tab"
			aria-selected={row.id === activeId}
			aria-label={row.size === "icon" ? title : undefined}
			tabindex="0"
		>
			<!-- The thing's own icon wins over the tab's stamped one, which
			     wins over the species default. -->
			<!-- A chat that is replying shows the ∴ working in place of
			     its icon, where a browser tab shows its page loading. A
			     reply that landed while the tab was in the background
			     leaves the sidebar's unread dot on the icon until you
			     open it. -->
			<span class="tab-glyph">
				{#if chatId && chatActivity.running(chatId)}
					<span class="tab-running" role="img" aria-label="Replying">
						<ThinkingMark depth={3} size={14} />
					</span>
				{:else if webLoading(tab)}
					<svg class="tab-loading" viewBox="0 0 16 16" role="img" aria-label="Loading">
						<circle class="track" cx="8" cy="8" r="6" />
						<circle class="arc" cx="8" cy="8" r="6" stroke-dasharray="11.3 37.7" />
					</svg>
				{:else if !row.glyph && webIcon(tab)}
					<Favicon src={webIcon(tab) ?? ""} size={14} />
				{:else if glyph && isEmoji(glyph)}
					<span class="tab-emoji">{glyph}</span>
				{:else}
					<Icon
						icon={glyph}
						class="tab-icon"
						style={identity.color && !row.glyph ? `color: ${accentCss(identity.color)}` : undefined}
					/>
				{/if}
				{#if row.dot || (chatId && row.id !== activeId && chatActivity.unread(chatId))}
					<span class="tab-unread" role="img" aria-label={row.dot ? "New" : "New reply"}></span>
				{/if}
			</span>
			{#if row.size !== "icon"}
				{#if row.id === renamingId}
					<span class="rename-sizer" data-value={renameValue}>
						<input
							type="text"
							class="rename-input"
							size="1"
							aria-label="Name"
							bind:value={renameValue}
							onkeydown={handleRenameKeydown}
							onblur={handleRenameSubmit}
							onclick={(e) => e.stopPropagation()}
							use:focusAndSelect
						/>
					</span>
				{:else}
					<span class="tab-label" use:fadeWhenClipped={title}>
						<span class="tab-label-text" data-tip-text>{title}</span>
					</span>
				{/if}
			{/if}
			{#if row.closable}
				<button class="tab-close" onclick={(e) => handleClose(e, row.id)} aria-label="Close tab">
					<AtlasIcon name="close" size={14} bare />
				</button>
			{/if}
		</div>
	{/each}
</div>

{#if cardRow && cardAnchor && cardActionList.length >= 3}
	<TabHoverCard
		anchor={cardAnchor}
		title={titleOf(cardRow)}
		actions={cardActionList}
		onenter={keepCard}
		onleave={leaveCard}
	/>
{/if}

<style>
	.tabs-scroll {
		display: flex;
		align-items: center;
		gap: 4px;
		overflow-x: auto;
		/* Only as wide as its tabs, so what follows the row sits right after
		   the last one, where the next tab will appear (Brave, Safari). It
		   shrinks and scrolls once the tabs outgrow the strip. */
		flex: 0 1 auto;
		min-width: 0;
		scrollbar-width: none;
		/* A scroller clips on both axes, and the selected tab's glass casts a
		   soft lift past its edges. The padding is that room, and the
		   negative margin gives it back to the layout. */
		align-self: stretch;
		padding: 0 4px;
		margin: 0 -4px;
		scroll-padding-inline: 4px;
		/* Only the tabs take the pointer, so the gaps between tabs still move
		   the window. */
		pointer-events: none;
	}

	.tabs-scroll > :global(*) {
		pointer-events: auto;
	}

	.tabs-scroll::-webkit-scrollbar {
		display: none;
	}

	/* A row with more tabs than room fades at the edge it scrolls toward. */
	.tabs-scroll.fade-back {
		mask-image: linear-gradient(to right, transparent, black 24px);
	}

	.tabs-scroll.fade-on {
		mask-image: linear-gradient(to right, black calc(100% - 24px), transparent);
	}

	.tabs-scroll.fade-back.fade-on {
		mask-image: linear-gradient(to right, transparent, black 24px, black calc(100% - 24px), transparent);
	}

	/* A tab is a pill on the strip. The one you are on is the shell's
	   glass (`.lq`, app.css); the others are their icon and label,
	   with a wash under the pointer. */
	.tab {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 0 12px;
		position: relative;
		height: var(--strip-tab-h, 28px);
		border: none;
		border-radius: var(--radius-md);
		/* No background of its own: the tab you are on takes the glass's
		   (`.lq`), which a background here would override. */
		color: var(--color-foreground-muted);
		/* The sidebar rows' size, so the header and the column read as one. */
		font-size: 13px;
		/* The arrow, as a browser tab has. The drag library sets an inline
		   grab cursor on every tab it can drag, hence !important. */
		cursor: default !important;
		white-space: nowrap;
		/* Every tab is the same width whatever its title, so the strip reads
		   as a row of equal slots and a tab does not jump when its chat names
		   itself. The title fades where it is cut and the hover card shows it
		   whole. In a crowded strip the tabs shrink together, down to the
		   strip's floor (`--tab-min`). */
		flex: 0 1 200px;
		width: 200px;
		min-width: var(--tab-min, 36px);
		/* Switching tabs moves the glass at once, as in a browser: the glass,
		   its edge and the ink change in one frame (`.tab.active`). Only the
		   hover wash fades. Opening and closing a tab are transitions
		   (unfold, foldAway), so the tabs already open when the window loads
		   do not animate in. */
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-glass);
	}

	.tab:hover {
		color: var(--color-foreground);
	}

	.tab:not(.active):hover {
		background-color: var(--hover-bg);
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	/* Rows and tabs take the press fill (design.md, "Grays"). The glass of
	   the tab you are on sinks a little instead, and springs back. */
	.tab:not(.active):active {
		background-color: var(--press-bg);
		transition-duration: var(--motion-press);
	}

	.tab.active:active {
		transform: scale(var(--press-scale));
		transition-duration: 0s, 0s, var(--motion-press);
	}

	/* The tab you are on: full ink on glass. Never marked by weight: a
	   bolder label is a wider one, and every tab to its right moved when you
	   switched. */
	.tab.active {
		/* The tab you are on keeps its full width in a crowded strip; the
		   others shrink and then scroll. Squeezed to its minimum, it lost its
		   label and its × ran into the next tab. */
		flex-shrink: 0;
		color: var(--color-foreground);
		text-shadow: none;
		/* Lit in one frame when you switch to it; the page under it is what
		   arrives ($lib/tabs/arrive). */
		transition-duration: 0s, 0s, var(--motion-release);
	}

	/* A closing tab takes no pointer, so the tab gliding in under it does.
	   It keeps its look while it fades: the tab that takes over is active
	   from the first frame, and the two cross-fade. */
	.tab:global(.closing) {
		pointer-events: none;
	}

	/* In split view two tabs are "active" at once and only one takes your
	   typing. Both stay joined to their cards, as each is the top of its
	   own page. The one in the pane you are not in dims its ink, so the
	   focused pane's tab is the only one that reads as selected. */
	.tab.active:not(.active-in-active-pane) {
		color: var(--color-foreground-muted);
	}

	.tab.active:not(.active-in-active-pane) :is(:global(.tab-icon), .tab-label) {
		opacity: 0.85;
	}

	/* The dragged tab: the whole pill, lifted off the strip. It takes the
	   active tab's fill whichever tab it was, tilts a little and rises on a
	   soft shadow. Over a pane it can be dropped into it straightens and
	   takes the accent edge (SplitContainer sets .tab-docking). The library
	   copies the source's computed styles inline, hence !important. */
	:global(.tab.tab-lifted) {
		/* A tab whose web page has a color (tabs on top) keeps it in the air. */
		background: var(--tint-paper, var(--color-page)) !important;
		border-color: transparent !important;
		border-radius: var(--radius-lg) !important;
		color: var(--tint-ink, var(--color-foreground)) !important;
		/* The tab you are on stands taller to join the card; in the air it is a pill like the rest. */
		height: var(--strip-tab-h, 28px) !important;
		opacity: 1 !important;
		/* design-ok: a dragged tab floats above the window; the shadow is its lift */
		box-shadow: inset 0 0 0 1px var(--card-edge), 0 10px 24px -8px rgb(0 0 0 / 0.28), 0 2px 6px -2px rgb(0 0 0 / 0.12) !important;
		scale: 1.06;
		rotate: -2deg;
		animation: -global-tab-lift var(--motion-enter) var(--ease-premium) both !important;
	}

	/* Nothing on a tab in the air can be clicked, and the label gets the
	   close button's room in the copy's fixed width. */
	:global(.tab.tab-lifted .tab-close) {
		display: none !important;
	}

	:global(.tab.tab-lifted.tab-docking) {
		/* design-ok: a dragged tab floats above the window; the shadow is its lift */
		box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--color-primary) 70%, transparent), 0 6px 16px -8px rgb(0 0 0 / 0.24) !important;
		scale: 1;
		rotate: 0deg;
		animation: -global-tab-dock var(--motion-state) var(--ease-premium) both !important;
	}

	/* Let go over the sidebar: the tab fades where it was dropped, since the
	   library would otherwise fly it home as if the drop were refused
	   (dndManager `release`). */
	:global(.tab.tab-lifted.tab-landed) {
		animation: -global-tab-land var(--motion-hover-in) var(--ease-premium) forwards !important;
	}

	@keyframes -global-tab-land {
		to {
			opacity: 0;
			scale: 0.9;
		}
	}

	@keyframes -global-tab-lift {
		from {
			scale: 1;
			rotate: 0deg;
		}
	}

	@keyframes -global-tab-dock {
		from {
			scale: 1.06;
			rotate: -2deg;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		:global(.tab.tab-lifted),
		:global(.tab.tab-lifted.tab-docking) {
			rotate: 0deg;
			scale: 1;
			animation: none !important;
		}

		:global(.tab.tab-lifted.tab-landed) {
			opacity: 0 !important;
		}
	}

	/* A tab that shows its icon alone: a compacted side tab (the "Compact /
	   Expand" action, stored as `pinned`) or a door on the top strip. Narrow
	   is legible from being narrow, so it takes no fill or accent of its
	   own. */
	.tab.pinned {
		flex: 0 0 auto;
		width: auto;
		min-width: auto;
		max-width: none;
		padding: 0 8px;
		gap: 0;
	}

	/* Tabs on top (TabStrip, which sets `--joined-tab-h` and `--tab-foot`):
	   the row stands on the main card's top edge, and the tab you are on
	   joins the card. It takes the card's paper, or its web page's own
	   color (`tabs/pageTint`), with the card's edge on its top and sides,
	   and its foot curves out into the card's top edge, as a browser tab's
	   does. It has no glass, lift or press of its own: it is the card's top.
	   The tabs you are not on keep their pill, level with its middle. */
	.tabs-scroll.joined {
		align-items: flex-end;
		/* Room for the feet, which reach past the tab's sides. */
		padding: 0 var(--tab-foot);
		margin: 0 calc(-1 * var(--tab-foot));
		scroll-padding-inline: var(--tab-foot);
	}

	/* The tab you are on reaches 1px into the card, over its top edge
	   (TabStrip), so the pills stand that much higher. */
	.joined .tab {
		margin-bottom: var(--strip-lift);
	}

	.joined .tab:not(.pinned) {
		flex-basis: 172px;
		width: 172px;
	}

	/* A short line between two tabs you are not on, in the gap between
	   them. It goes while either one shows its hover. */
	.joined .tab:not(.active):not(.pinned) + .tab:not(.active):not(.pinned)::before {
		content: "";
		position: absolute;
		left: -2.5px;
		top: 50%;
		width: 1px;
		height: 14px;
		transform: translateY(-50%);
		background: var(--color-border);
		pointer-events: none;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.joined .tab:hover + .tab::before,
	.joined .tab:hover::before {
		opacity: 0;
	}

	.joined .tab.active {
		--tab-edge: var(--card-edge);
		--tab-paper: var(--tint-paper, var(--color-page));
		z-index: 1;
		height: calc(var(--joined-tab-h) + 1px);
		margin-bottom: 0;
		border-radius: var(--radius-md) var(--radius-md) 0 0;
		background-color: var(--tab-paper);
		/* design-ok: the card's 1px edge, carried up the tab's sides and top */
		box-shadow:
			inset 1px 0 var(--tab-edge),
			inset -1px 0 var(--tab-edge),
			inset 0 1px var(--tab-edge);
	}

	.joined .tab.active:active {
		transform: none;
	}

	/* The page's color is the tab's outline; the card's edge would draw a
	   gray line around it. A color near black or white keeps the edge, as
	   the card does, or the tab would melt into the desk (`tint.edge`). */
	.joined .tab.active.tinted {
		--tab-edge: var(--tab-paper);
	}

	.joined .tab.active.tinted.edged {
		--tab-edge: var(--card-edge);
	}

	/* Ink, hover and press on the page's color. */
	.tab.tinted {
		--color-foreground: var(--tint-ink);
		--color-foreground-muted: var(--tint-muted);
		--hover-bg: var(--tint-hover);
		--press-bg: var(--tint-press);
	}

	/* Each foot is a square beside the tab's base, in the tab's paper
	   outside a quarter circle, with the edge along the curve. It also
	   covers the tab's side edge where the tab meets the card. The circle's
	   middle sits half a pixel in and up, so its edge runs on from the
	   middle of the tab's side edge into the middle of the card's. */
	.joined .tab.active::before,
	.joined .tab.active::after {
		content: "";
		position: absolute;
		bottom: 0;
		width: calc(var(--tab-foot) + 1px);
		height: var(--tab-foot);
		pointer-events: none;
		--foot: transparent calc(var(--tab-foot) - 0.5px), var(--tab-edge) calc(var(--tab-foot) - 0.5px),
			var(--tab-edge) calc(var(--tab-foot) + 0.5px), var(--tab-paper) calc(var(--tab-foot) + 0.5px);
	}

	.joined .tab.active::before {
		left: calc(-1 * var(--tab-foot));
		background: radial-gradient(circle at 0.5px -0.5px, var(--foot));
	}

	.joined .tab.active::after {
		right: calc(-1 * var(--tab-foot));
		background: radial-gradient(circle at calc(100% - 0.5px) -0.5px, var(--foot));
	}

	:global(.tab-icon) {
		flex-shrink: 0;
		font-size: 14px;
		opacity: 0.7;
	}

	.tab.active :global(.tab-icon) {
		opacity: 1;
	}

	.tab-glyph {
		position: relative;
		display: flex;
		flex-shrink: 0;
	}

	.tab-running {
		display: flex;
		color: var(--color-foreground-muted);
	}

	/* A loading web page: a short arc turns in the icon's place until the
	   page has loaded. */
	.tab-loading {
		width: 14px;
		height: 14px;
		color: var(--color-foreground-muted);
		animation: tab-loading-turn 0.9s linear infinite;
	}

	.tab-loading circle {
		fill: none;
		stroke-width: 1.6;
	}

	.tab-loading .track {
		stroke: var(--color-border);
	}

	.tab-loading .arc {
		stroke: currentColor;
		stroke-linecap: round;
	}

	@keyframes tab-loading-turn {
		to {
			transform: rotate(360deg);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.tab-loading {
			animation: none;
		}
	}

	/* The sidebar row's unread dot (HomePanel), on the icon's corner as a
	   browser badges a tab. The desk-colored ring keeps it off the glyph.
	   It arrives once and then holds still. */
	.tab-unread {
		position: absolute;
		top: -2px;
		right: -3px;
		width: 6px;
		height: 6px;
		border-radius: var(--radius-full);
		background: var(--color-primary);
		/* design-ok: the dot's cut-out ring in the desk's color, not depth */
		box-shadow: 0 0 0 2px var(--desk);
		animation: unread-in var(--motion-enter) var(--ease-premium);
	}

	@keyframes unread-in {
		from {
			transform: scale(0.6);
			opacity: 0;
		}
	}

	/* A crowded row: the tabs you are not on show only their icon. */
	.compact .tab:not(.active) {
		padding: 0 10px;
		gap: 0;
	}

	.compact .tab:not(.active) .tab-label,
	.compact .tab:not(.active):not(:hover) .tab-close {
		display: none;
	}

	.tab-label {
		position: relative;
		min-width: 0;
		overflow: hidden;
		flex: 1;
		text-align: left;
		height: 1.35em;
		line-height: 1.35em;
	}

	.tab-label-text {
		display: block;
		overflow: hidden;
		white-space: nowrap;
	}

	/* A title that does not fit fades out over its last 24px. */
	.tab-label:global(.clipped) {
		mask-image: linear-gradient(to right, black calc(100% - 24px), transparent);
	}

	@media (prefers-reduced-motion: reduce) {
		.tab,
		.tab-close {
			transition: none;
		}

		.tab.active:active {
			transform: none;
		}

		.tab-unread {
			animation: none;
		}
	}

	/* Renaming: the tab is the field (app.css). It outranks the glass of
	   the tab you are on and the hover wash. The × can't be seen or
	   pressed while you type. */
	.tab.renaming .tab-close {
		visibility: hidden;
	}

	/* The field takes the label's room. */
	.tab.renaming .rename-sizer {
		flex: 1;
	}

	.tab.renaming,
	.tab.renaming:hover {
		background: var(--rename-fill);
		color: var(--color-foreground);
		outline: 1px solid var(--rename-edge);
		outline-offset: -1px;
		cursor: text;
	}

	.tab-emoji {
		font-size: 14px;
		line-height: 14px;
		width: 14px;
		text-align: center;
		flex-shrink: 0;
	}

	/* The × sits over the end of the tab rather than beside the title, so
	   a tab whose × is hidden gives its title the full width. While the ×
	   shows, the title stops short of it and fades before it. */
	.tab-close {
		position: absolute;
		top: calc(50% - 10px);
		right: 8px;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 20px;
		height: 20px;
		padding: 0;
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--color-foreground-muted);
		font-size: 13px;
		cursor: pointer;
		opacity: 0;
		transition:
			opacity var(--motion-hover-out) var(--ease-premium),
			background-color var(--motion-hover-out) var(--ease-premium);
		flex-shrink: 0;
	}

	/* A row's only tab hides its × until you point at it: shown at rest, it
	   offers to close the one view you have. */
	.tab:hover .tab-close,
	.tab.active:not(.only) .tab-close {
		opacity: 1;
	}

	.tab:has(.tab-close):hover .tab-label,
	.tab.active:not(.only):has(.tab-close) .tab-label {
		margin-right: 20px;
	}

	/* A compact tab shows its icon and, on hover, its × beside it. */
	.compact .tab:not(.active) .tab-close {
		position: static;
	}

	/* Neutral, not red. Red is for destructive-with-consequence; closing a tab
	   loses nothing and is one ⌘⇧T away from undone. */
	.tab-close:hover {
		background: var(--active-bg);
		color: var(--color-foreground);
	}

	.tab-close:active {
		background: var(--press-bg);
	}

	.tab-close:focus-visible {
		opacity: 1;
	}

	/* The slot a dragged tab will take. The library keeps the tab's own
	   width open there and hides it; the slot shows as the drop tint, and
	   moves along the row as the neighbours slide aside. */
	:global(.tabs-scroll > [data-is-dnd-shadow-item-internal]) {
		visibility: visible !important;
		background: var(--drop-tint) !important;
		animation: none !important;
	}

	:global(.tabs-scroll > [data-is-dnd-shadow-item-internal] > *) {
		visibility: hidden;
	}

	/* The slot is a place, not a tab: no glass, even when the tab in your
	   hand was the one you were on. */
	:global(.tabs-scroll > [data-is-dnd-shadow-item-internal]) {
		border-color: transparent !important;
		box-shadow: none !important;
		backdrop-filter: none !important;
	}
</style>
