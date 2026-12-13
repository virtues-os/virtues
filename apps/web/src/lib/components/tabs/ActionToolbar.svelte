<script lang="ts">
	/**
	 * A page's toolbar on the desktop. TabContent draws it above each tab's
	 * view, so no view lays out its own. It takes one of two shapes, by
	 * where its tab is.
	 *
	 * In the main view it is the main header, the first row of the card and
	 * the window's top row (the sidebar's first row and the side pane's
	 * strip stand on its line). The left end moves the window back and
	 * forward; with the sidebar hidden, the Mac app's traffic lights and the
	 * icon that shows the sidebar come first. The middle names the page all
	 * the time, after the project it is filed in: "Half marathon › Shoes for
	 * the long runs". The name is the last segment of the page's path
	 * (`tabs/crumbs.ts`, or the path a view publishes with
	 * `paneActions.setCrumbs`), or the tab's name when the path leaves the
	 * page out. The project is the path's project segment, or else the
	 * project holding the page (`projectStore.holding`). Click the name to
	 * see where the page lives (`pathMenuItems`: its parents, then the page,
	 * then Rename); double-click it to rename in place, right-click for its
	 * actions. A view that gives its page `choices` (the Inbox's views) makes
	 * the name their menu instead. The right end holds the page's status
	 * mark (`usePageStatus`), then what the page lets you do: the controls a
	 * view hands over with `usePageActions`, then the buttons it publishes
	 * with `paneActions.set`, two inline and the rest behind a `···`, then
	 * the page's width (`usePageWidth`) on every page that has a column of
	 * content, and last the side pane's toggle (⌘\). On a new chat the
	 * header keeps only Back and Forward and draws no line under itself, so
	 * the picture meets the window's edge; the side toolbar draws no line
	 * there either.
	 *
	 * A web page's middle is its address (WebBar), with Reload before it,
	 * since its tab names it; the Downloads button (WebDownloads) stands
	 * before the side pane's toggle once there is a download. Holding or
	 * right-clicking Back or Forward lists the page's own history
	 * (webHistoryMenu), and a line along the header's rule says how far a
	 * load has come (WebBar's WebProgress).
	 *
	 * In the side pane it is a shorter row under the strip, whose tab
	 * already names the page, so it shows no name: Back and Forward for that
	 * tab, the status as a line of text, then at the right the view's
	 * controls, Pin, and More, which holds the page's actions and its width.
	 * A view whose controls carry a More of their own gets no second one
	 * for the width alone: the width is chosen for every page of its kind,
	 * so the main header sets it.
	 *
	 * Search is not here: it searches everything, so it sits at the end of
	 * the sidebar's first row (WindowHeader) and on ⌘K.
	 */
	import Icon from "$lib/components/Icon.svelte";
	import AtlasIcon, { SHELL_GLYPH_PX } from "$lib/components/sidebar/AtlasIcon.svelte";
	import { search } from "$lib/stores/search.svelte";
	import { showNewMenu } from "$lib/utils/newActions";
	import HeaderMark from "./HeaderMark.svelte";
	import { isNewChat, isTemporaryRoute } from "$lib/components/chat/state/chatRoute";
	import PanelGlyph from "./PanelGlyph.svelte";
	import { paneActions } from "$lib/stores/paneActions.svelte";
	import { pageWidth, PAGE_WIDTHS } from "$lib/stores/pageWidth.svelte";
	import { contextMenu, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { sidebarState } from "$lib/stores/sidebarState.svelte";
	import { showHiddenSidebarMenu } from "$lib/sidebar/hiddenMenu";
	import { homeShown } from "$lib/stores/homeShown.svelte";
	import { pinsStore } from "$lib/stores/pins.svelte";
	import { canPin, pinMenuItem } from "$lib/pins/pinAction";
	import { trafficLights } from "$lib/tauri/trafficLights.svelte";
	import { onScene } from "$lib/backgrounds/onScene.svelte";
	import { crumbsForRoute, hasParentPages, pathMenuItems } from "$lib/tabs/crumbs";
	import { projectOf } from "$lib/tabs/itemProject";
	import { fadeWhenClipped } from "$lib/actions/fadeWhenClipped";
	import { getProjectMenuItems } from "$lib/utils/contextMenuItems";
	import { identityOf, ownedRef, renameRef } from "$lib/refs/identity.svelte";
	import type { Tab } from "$lib/tabs/types";
	import { tabGlyph } from "$lib/tabs/tabGlyph";
	import { isEmoji } from "$lib/utils/iconHelpers";
	import { portal } from "$lib/actions/portal";
	import { dndManager } from "$lib/stores/dndManager.svelte";
	import { mentionableUrl, targetForTab } from "$lib/utils/projectActions";
	import { webPageId, webPages } from "$lib/stores/webPages.svelte";
	import { quintOut } from "svelte/easing";
	import { motionMs } from "$lib/utils/motion";

	let { tab }: { tab: Tab } = $props();

	const surface = $derived(windowShellStore.surfaceOf(tab.id) ?? undefined);
	/** The side pane's toolbar, under the strip that names the tab. */
	const inSide = $derived(surface === "side");
	/** A new chat in the main view stands on the picture (SplitContainer):
	 *  its header keeps only Back and Forward and draws no line. A new chat
	 *  in the side pane is plain paper, like any page there. */
	const onPicture = $derived(!inSide && homeShown.has(tab.id));
	/** With the side pane open, the surface you are not in: its bar dims, as its tab does. */
	const idle = $derived(
		windowShellStore.sideOpen && !!surface && windowShellStore.focus !== surface,
	);
	/** A web page steps through its own site's history before the shell's. */
	const web = $derived(tab.type === "web" ? webPages.get(webPageId(tab.route)) : undefined);
	/** A failed load over a page that had opened: Back puts its message
	 *  away and shows that page again. */
	const backClears = $derived(!!web?.error && !web.loading && web.loaded);
	const canGoBack = $derived(backClears || !!web?.back || (!!surface && windowShellStore.canGoBack(surface)));
	const canGoForward = $derived(!!web?.forward || (!!surface && windowShellStore.canGoForward(surface)));
	function back() {
		if (holdOpened) holdOpened = false;
		else if (backClears && web) webPages.clearError(web.id);
		else if (web?.back) webPages.step(web.id, "back");
		else if (surface) windowShellStore.goBack(surface);
	}
	function forward() {
		if (holdOpened) holdOpened = false;
		else if (web?.forward) webPages.step(web.id, "forward");
		else if (surface) windowShellStore.goForward(surface);
	}

	/** Holding Back or Forward this long lists the page's history, as a browser does. */
	const HOLD_MS = 450;
	/** The list opened on a hold, so letting go is not also a click. */
	let holdOpened = false;

	function holdHistory(e: PointerEvent, dir: "back" | "forward") {
		// A hold that ended off the button left no click to reset this.
		holdOpened = false;
		if (!web?.url || e.button !== 0) return;
		const el = e.currentTarget as HTMLElement;
		const timer = setTimeout(() => {
			holdOpened = true;
			void openHistory(el, dir);
		}, HOLD_MS);
		const cancel = () => clearTimeout(timer);
		el.addEventListener("pointerup", cancel, { once: true });
		el.addEventListener("pointerleave", cancel, { once: true });
	}

	function historyMenu(e: MouseEvent, dir: "back" | "forward") {
		if (!web?.url) return;
		e.preventDefault();
		void openHistory(e.currentTarget as HTMLElement, dir);
	}

	async function openHistory(el: HTMLElement, dir: "back" | "forward") {
		const id = web?.id;
		const { showWebHistory } = await import("./webHistoryMenu");
		if (!id || !(await showWebHistory(el, id, dir))) holdOpened = false;
	}

	// The page's name as its tab shows it (WindowTabBar's `tabLook`).
	const title = $derived(identityOf(tab.route, { title: tab.label, icon: null, color: null }).title);
	const path = $derived(paneActions.crumbsFor(tab.id) ?? crumbsForRoute(tab.route, title));
	const page = $derived(path.withoutPage ? undefined : path.crumbs.at(-1));
	/** The views a page offers on its name (the Inbox's), and then the name
	 *  is the segment before the view's. */
	const choices = $derived(page?.menu);
	const name = $derived((choices ? path.crumbs.at(-2)?.label : page?.label) ?? title);

	/**
	 * The project the page is filed in, named before it (`tabs/itemProject`).
	 * A project's own page names only itself.
	 */
	const project = $derived(tab.route.startsWith("/project/") ? null : projectOf(tab.route, path.crumbs));

	// Only a thing with a name of its own renames here, through the same
	// path as the tab and the sidebar (`renameRef`), so they all move together.
	const renamable = $derived(!!ownedRef(tab.route) && !choices);
	/** The name opens a menu: the page's views, or the pages above it. */
	const menu = $derived(!!choices || hasParentPages(path));
	/** The name being typed, while the name is a field. */
	let draft = $state<string | null>(null);

	function startRename() {
		if (renamable) draft = name;
	}

	function commitRename() {
		const next = draft?.trim();
		draft = null;
		if (!next || next === name) return;
		void renameRef(tab.route, next);
	}

	/** The page opens on a cover drawn under the bar (`CrumbPath.overCover`). */
	const over = $derived(!!path.overCover);

	/** Whether the view under the bar has scrolled, so content passes under it. */
	let scrolled = $state(false);

	/**
	 * Watches scrolling anywhere in the view drawn under the bar. Scroll events
	 * do not bubble, so this listens in the capture phase. A view can hold more
	 * than one scroller, so each one scrolled away from its top is kept, and the
	 * bar counts as scrolled while any of them is.
	 */
	function watchScroll(bar: HTMLElement) {
		const view = bar.parentElement;
		if (!view) return;
		const away = new Set<Element>();
		const onScroll = (e: Event) => {
			const el = e.target;
			if (!(el instanceof Element)) return;
			if (el.scrollTop > 0) away.add(el);
			else away.delete(el);
			for (const other of away) if (!other.isConnected) away.delete(other);
			scrolled = away.size > 0;
		};
		view.addEventListener("scroll", onScroll, { capture: true, passive: true });
		return {
			destroy() {
				view.removeEventListener("scroll", onScroll, { capture: true });
			},
		};
	}

	function renameKeydown(e: KeyboardEvent) {
		if (e.key === "Enter") {
			e.preventDefault();
			commitRename();
		} else if (e.key === "Escape") {
			e.preventDefault();
			draft = null;
		}
	}

	// Selecting the name lets you type over it.
	function focusAndSelect(node: HTMLInputElement) {
		node.focus();
		node.select();
	}

	// ── The left end ──────────────────────────────────────────────────────
	// With the sidebar hidden the main header starts at the window's air,
	// under the Mac app's traffic lights, so it leaves them their room
	// before the icon that shows the sidebar. Search, which stands in the
	// sidebar's top row while it shows, comes with that icon. New comes too
	// when the sidebar is hidden completely: with its icons kept, Create is
	// among them (SidebarRail).

	/** The ∴ as a square, the size of the icons beside it. */
	const MARK_PX = 28;
	/** Between the zoom button and the first icon. */
	const LIGHTS_GAP_PX = 12;
	/** The bar's own padding at its left end (`.action-toolbar`). */
	const BAR_PAD_PX = 12;
	/** In tabs on top the strip holds these icons (TabStrip), so the header has none. */
	const sidebarHidden = $derived(!inSide && sidebarState.collapsed && !sidebarState.tabsShown);
	/**
	 * The show-sidebar, Search and New icons come and go with the sidebar:
	 * the row opens to their width and they fade in, on the sidebar's
	 * timing (themes.css, --motion-sidebar), so Back, Forward and the
	 * page's name slide aside instead of jumping.
	 */
	function lead(node: HTMLElement) {
		if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return { duration: 0 };
		const width = node.offsetWidth;
		const duration = motionMs("--motion-sidebar", 380);
		return {
			duration,
			easing: quintOut,
			css: (t: number) => `overflow: hidden; width: ${t * width}px; opacity: ${t};`,
		};
	}

	const lightsRoom = $derived(
		sidebarHidden && trafficLights.shown
			? Math.max(0, trafficLights.end + LIGHTS_GAP_PX - (sidebarState.hiddenWidth + 1) - BAR_PAD_PX)
			: 0,
	);

	/** The main view is a new chat, empty and not temporary: New stands for it. */
	const onNewChat = $derived(isNewChat(tab.route) && !isTemporaryRoute(tab.route));

	let newMenuOpen = $state(false);
	$effect(() => {
		if (!contextMenu.visible) newMenuOpen = false;
	});

	/** The New menu (`showNewMenu`), under the New icon. */
	function openNewMenu(button: HTMLElement) {
		const r = button.getBoundingClientRect();
		showNewMenu({ x: r.left, y: r.top, width: r.width, height: r.height });
		newMenuOpen = true;
	}

	/** Whether the side pane shows, for the toggle at the right end. */
	const paneOpen = $derived(windowShellStore.sideOpen);

	const status = $derived(paneActions.statusFor(tab.id));
	const statusIcon = $derived(status?.icon);
	const controls = $derived(paneActions.snippetsFor(tab.id));
	const actions = $derived(paneActions.for(tab.id));
	const INLINE_ACTION_LIMIT = 2;
	const inlineActions = $derived(actions.slice(0, INLINE_ACTION_LIMIT));
	const overflowActions = $derived(actions.slice(INLINE_ACTION_LIMIT));

	/** Whether the name's menu is open. */
	let menuOpen = $state(false);

	// ── Dragging the name ─────────────────────────────────────────────────
	// The main header's name drags as a side tab does: onto a project row to
	// file the item, or onto a composer to mention it (dndManager.liftName).
	// It dims while it is in the air, and a pill with the item's icon and
	// name follows the pointer. A press that moves less than this is a
	// click, which opens the name's menu as before.

	const LIFT_PX = 4;
	const liftable = $derived(!inSide && (!!targetForTab(tab) || !!mentionableUrl(tab.route)));
	const liftedHere = $derived(dndManager.lifted?.tab.id === tab.id);

	/** Ends a press on the name; `land` false cancels a drag in the air. */
	let endPress: ((land: boolean) => void) | null = null;

	function pressName(e: PointerEvent) {
		if (e.button !== 0 || !liftable || draft !== null) return;
		endPress?.(false);
		const x0 = e.clientX;
		const y0 = e.clientY;
		let lifted = false;
		const move = (m: PointerEvent) => {
			if (!lifted) {
				if (Math.hypot(m.clientX - x0, m.clientY - y0) < LIFT_PX) return;
				lifted = true;
				contextMenu.hide();
				dndManager.liftName(tab, m.clientX, m.clientY);
			}
			dndManager.moveName(m);
		};
		const up = () => endPress?.(true);
		const cancel = () => endPress?.(false);
		const escape = (k: KeyboardEvent) => {
			if (k.key !== "Escape" || !lifted) return;
			k.preventDefault();
			k.stopPropagation();
			cancel();
		};
		endPress = (land) => {
			endPress = null;
			window.removeEventListener("pointermove", move);
			window.removeEventListener("pointerup", up);
			window.removeEventListener("pointercancel", cancel);
			window.removeEventListener("keydown", escape, { capture: true });
			if (!lifted) return;
			dndManager.dropName(land);
			// The click that ends a drag does not open the name's menu.
			const swallow = (c: MouseEvent) => {
				c.stopPropagation();
				c.preventDefault();
			};
			window.addEventListener("click", swallow, { capture: true, once: true });
			setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
		};
		window.addEventListener("pointermove", move);
		window.addEventListener("pointerup", up);
		window.addEventListener("pointercancel", cancel);
		window.addEventListener("keydown", escape, { capture: true });
	}

	// A drag never outlives its header: unmounted mid-drag, it is cancelled.
	$effect(() => () => endPress?.(false));

	function showMenu(e: MouseEvent) {
		const items = choices
			? choices.items()
			: pathMenuItems(path, name, (route) => windowShellStore.open(route, { surface }), renamable ? startRename : undefined);
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: rect.left, y: rect.bottom }, items, {
			anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
			placement: "bottom-start",
		});
		menuOpen = true;
	}

	// A double-click opens the menu on its first click; the rename wins.
	function renameFromMenu() {
		if (!renamable) return;
		contextMenu.hide();
		startRename();
	}

	// The menu closes on its own terms: a choice, a click elsewhere, Escape.
	$effect(() => {
		if (!contextMenu.visible) menuOpen = false;
	});

	/** The page's own actions, on the name's right-click. */
	function showPageMenu(e: MouseEvent) {
		if (!renamable) return;
		e.preventDefault();
		const items: ContextMenuItem[] = [
			{ id: "rename", label: "Rename", icon: "mynaui:edit", action: startRename },
			...getProjectMenuItems(tab.route, title),
		];
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	const declared = $derived(pageWidth.declaredFor(tab.id));
	const width = $derived(declared ? pageWidth.widthFor(declared.kind, declared.initial, declared.sheet) : undefined);
	const widthLabel = $derived.by(() => {
		const label = PAGE_WIDTHS.find((w) => w.value === width)?.label;
		return declared && width !== "full" && pageWidth.fit ? `${label}, fitted` : label;
	});

	/**
	 * Fill or fit, which is one choice for every page, then the widths this
	 * page's content can take, the page's own marked as its default. Full content already fills the pane, so Fit
	 * waits for a narrower width.
	 */
	function showWidths(e: MouseEvent) {
		e.stopPropagation();
		const d = declared;
		if (!d) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const fits = pageWidth.fit;
		const items: ContextMenuItem[] = [
			{
				id: "page-fill",
				label: "Fill the pane",
				role: "menuitemradio",
				checked: !fits,
				action: () => pageWidth.setFit(false),
			},
			{
				id: "page-fit",
				label: "Fit the content",
				description: width === "full" ? "Pick a narrower width to use this." : "Your background shows either side.",
				role: "menuitemradio",
				checked: fits,
				disabled: width === "full",
				action: () => pageWidth.setFit(true),
				dividerAfter: true,
			},
			...PAGE_WIDTHS.filter((w) => w.value !== "sheet" || d.sheet).map((w) => ({
				id: `width-${w.value}`,
				label: w.value === d.initial ? `${w.label} (default)` : w.label,
				role: "menuitemradio" as const,
				checked: w.value === width,
				action: () => pageWidth.choose(d.kind, w.value, d.initial),
			})),
		];
		contextMenu.show(
			{ x: rect.right, y: rect.bottom + 4 },
			items,
			{
				anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
				placement: "bottom-end",
			},
		);
	}

	/** The side toolbar's More: every action the page publishes, then its width. */
	const showMore = $derived(actions.length > 0 || (!!declared && controls.length === 0));

	function openMore(e: MouseEvent) {
		e.stopPropagation();
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: rect.right, y: rect.bottom + 4 }, moreItems(), {
			anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
			placement: "bottom-end",
		});
	}

	function moreItems(): ContextMenuItem[] {
		const items: ContextMenuItem[] = actions.map((a) => ({
			id: a.id,
			label: a.label,
			icon: a.icon,
			disabled: a.disabled,
			checked: a.active,
			action: a.run,
		}));
		const d = declared;
		if (d) {
			items.push({
				id: "page-width",
				label: "Page width",
				icon: "mynaui:move-horizontal",
				dividerBefore: items.length > 0,
				submenu: PAGE_WIDTHS.filter((w) => w.value !== "sheet" || d.sheet).map((w) => ({
					id: `width-${w.value}`,
					label: w.value === d.initial ? `${w.label} (default)` : w.label,
					role: "menuitemradio" as const,
					checked: w.value === width,
					action: () => pageWidth.choose(d.kind, w.value, d.initial),
				})),
			});
		}
		return items;
	}

	const pinnable = $derived(canPin(tab.route));
	const pinned = $derived(pinnable && pinsStore.isPinned(tab.route));

	function pin() {
		void pinMenuItem({ url: tab.route, label: title, icon: tab.icon })?.action?.();
	}

	function showOverflow(e: MouseEvent) {
		e.stopPropagation();
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show(
			{ x: rect.left, y: rect.bottom + 4 },
			overflowActions.map((a) => ({
				id: a.id,
				label: a.label,
				icon: a.icon,
				disabled: a.disabled,
				checked: a.active,
				action: a.run,
			})),
		);
	}
</script>

<!-- The empty parts of the main header move the window in the Mac app,
     as the rest of the window's top row does: the attribute marks an
     element, not its children. -->
<div
	class="action-toolbar"
	class:side={inSide}
	class:web={!!web}
	class:bare={onPicture}
	class:idle
	class:scrolled
	class:over
	role="toolbar"
	aria-label={inSide ? "Side page" : "Page"}
	data-tauri-drag-region={inSide ? undefined : true}
	use:watchScroll
>
	{#snippet start()}
		{#if sidebarHidden}
			<!-- The icon that shows the sidebar again starts the row,
			     after the Mac app's lights, with Search and New beside it. -->
			<div class="lead" data-tauri-drag-region style:padding-left="{lightsRoom}px" transition:lead>
				<!-- The ∴ and its server menu, which the hidden sidebar's first row had. -->
				<HeaderMark width={MARK_PX} named={false} />
				<button
					class="action"
					onclick={() => sidebarState.toggle()}
					oncontextmenu={showHiddenSidebarMenu}
					aria-label="Show the sidebar"
					data-tip="Show the sidebar"
					data-tip-key="mod+b"
				>
					<PanelGlyph dir="show" />
				</button>
				<button
					class="action"
					onclick={() => search.show()}
					aria-label="Search"
					data-tip="Search"
					data-tip-key="mod+k"
				>
					<AtlasIcon name="search" size={SHELL_GLYPH_PX} bare />
				</button>
				{#if !sidebarState.railShown}
					<button
						class="action"
						class:toggled={newMenuOpen || onNewChat}
						onclick={(e) => openNewMenu(e.currentTarget)}
						aria-label="New"
						aria-haspopup="menu"
						aria-expanded={newMenuOpen}
						data-tip={newMenuOpen ? undefined : "New"}
					>
						<AtlasIcon name="new" size={SHELL_GLYPH_PX} bare />
					</button>
				{/if}
			</div>
		{/if}

		<div class="history">
			<button
				class="action"
				onclick={back}
				onpointerdown={(e) => holdHistory(e, "back")}
				oncontextmenu={(e) => historyMenu(e, "back")}
				disabled={!canGoBack}
				aria-label="Back"
				data-tip="Back"
			>
				<AtlasIcon name="back" size={16} bare />
			</button>
			<button
				class="action"
				onclick={forward}
				onpointerdown={(e) => holdHistory(e, "forward")}
				oncontextmenu={(e) => historyMenu(e, "forward")}
				disabled={!canGoForward}
				aria-label="Forward"
				data-tip="Forward"
			>
				<AtlasIcon name="forward" size={16} bare />
			</button>
		</div>
	{/snippet}

	<!-- On a new chat the left end stands on the picture, so it takes the
	     picture's ink. -->
	{#if onPicture}
		<div class="start" use:onScene>{@render start()}</div>
	{:else}
		{@render start()}
	{/if}

	{#if inSide}
		<!-- The tab above already names the page, so the side toolbar says
		     only how it stands. A web page puts its address here. -->
		<div class="side-status" data-tauri-drag-region>
			{#if web}
				<!-- Loaded with the first web page: the first paint has none. -->
				{#await import("./WebBar.svelte") then { default: WebBar }}
					<WebBar id={web.id} />
				{/await}
			{:else if status}
				<svelte:element
					this={status.run ? "button" : "span"}
					class="status"
					class:error={status.tone === "error"}
					class:runnable={!!status.run}
					role={status.run ? undefined : "status"}
					onclick={status.run}
					data-tip={status.tip}
					aria-label={status.tip ? `${status.label}. ${status.tip}` : undefined}
				>
					{#if statusIcon}<Icon icon={statusIcon} width="14" />{/if}
					<span class="status-label">{status.label}</span>
				</svelte:element>
			{/if}
		</div>

		<div class="actions">
			{#each controls as control, i (i)}
				<div class="controls">{@render control()}</div>
			{/each}
			{#if pinnable}
				<button
					class="action"
					class:toggled={pinned}
					aria-pressed={pinned}
					onclick={pin}
					aria-label={pinned ? "Unpin" : "Pin"}
					data-tip={pinned ? "Unpin" : "Pin"}
				>
					<Icon icon={pinned ? "mynaui:pin-solid" : "mynaui:pin"} />
				</button>
			{/if}
			{#if showMore}
				<button class="action" onclick={openMore} aria-haspopup="menu" aria-label="More" data-tip="More">
					<Icon icon="mynaui:dots" />
				</button>
			{/if}
		</div>
	{:else if web && !onPicture}
		<!-- A web page's middle is its address, with Reload before it. -->
		<div class="page-address">
			{#await import("./WebBar.svelte") then { default: WebBar }}
				<WebBar id={web.id} drag />
			{/await}
		</div>

		<div class="actions">
			{#if webPages.downloads.length}
				{#await import("./WebDownloads.svelte") then { default: WebDownloads }}
					<WebDownloads />
				{/await}
			{/if}
			{@render paneToggle()}
		</div>
	{:else if !onPicture}
		<div class="page-name" data-tauri-drag-region>
			{#if project}
				<button
					class="name crumb"
					use:fadeWhenClipped={project.label}
					onclick={() => windowShellStore.open(project.route, { label: project.label, surface })}
					data-tip="Open the project"><span class="name-text">{project.label}</span></button
				>
				<Icon icon="mynaui:chevron-right" width="12" class="crumb-sep" aria-hidden="true" />
			{/if}
			{#if draft !== null}
				<span class="rename-sizer name-field" data-value={draft}>
					<input
						class="name rename"
						size="1"
						bind:value={draft}
						onkeydown={renameKeydown}
						onblur={commitRename}
						aria-label="Name"
						use:focusAndSelect
					/>
				</span>
			{:else if menu}
				<button
					class="name choices"
					class:open={menuOpen}
					class:lifted={liftedHere}
					aria-haspopup="menu"
					aria-expanded={menuOpen}
					use:fadeWhenClipped={name}
					onpointerdown={pressName}
					onclick={showMenu}
					ondblclick={renameFromMenu}
					oncontextmenu={showPageMenu}>{#if over}<AtlasIcon name={path.glyph} size={14} bare />{/if}<span class="name-text">{name}</span><Icon icon="mynaui:chevron-down" width="12" class="name-chev" /></button
				>
			{:else}
				<!-- svelte-ignore a11y_no_static_element_interactions -->
				<span
					class="name"
					class:renamable
					class:lifted={liftedHere}
					aria-current="page"
					use:fadeWhenClipped={name}
					onpointerdown={pressName}
					ondblclick={startRename}
					oncontextmenu={showPageMenu}><span class="name-text">{name}</span></span
				>
			{/if}
		</div>

		<div class="actions">
			{#if status}
				<svelte:element
					this={status.run ? "button" : "span"}
					class="status"
					class:error={status.tone === "error"}
					class:runnable={!!status.run}
					role={status.run ? undefined : "status"}
					onclick={status.run}
					data-tip={status.tip}
					aria-label={status.tip ? `${status.label}. ${status.tip}` : undefined}
				>
					{#if statusIcon}<Icon icon={statusIcon} width="14" />{/if}
					<span class="status-label">{status.label}</span>
				</svelte:element>
			{/if}
			{#each controls as control, i (i)}
				<div class="controls">{@render control()}</div>
			{/each}
			{#each inlineActions as action (action.id)}
				<button
					class="action"
					class:primary={action.primary}
					class:toggled={action.active}
					aria-pressed={action.active !== undefined ? action.active : undefined}
					disabled={action.disabled}
					onclick={action.run}
					aria-label={action.label}
					data-tip={action.label}
				>
					<Icon icon={action.icon} />
					{#if action.primary}<span class="action-label">{action.label}</span>{/if}
				</button>
			{/each}

			{#if overflowActions.length > 0}
				<button class="action" onclick={showOverflow} aria-label="More actions" data-tip="More actions">
					<Icon icon="mynaui:dots" />
				</button>
			{/if}

			{#if declared}
				<button
					class="action"
					onclick={showWidths}
					aria-haspopup="menu"
					aria-label="Page width: {widthLabel}"
					data-tip="Page width: {widthLabel}"
				>
					<Icon icon="mynaui:move-horizontal" />
				</button>
			{/if}

			{@render paneToggle()}
		</div>
	{/if}
</div>

<!-- The side pane's tabs belong to this page: closed, they wait here, and
     the toggle opens the pane on them again. -->
{#snippet paneToggle()}
	<button
		class="action"
		class:toggled={paneOpen}
		aria-pressed={paneOpen}
		onclick={() => windowShellStore.toggleSidePane()}
		aria-label={paneOpen ? "Close the side pane" : "Open the side pane"}
		data-tip={paneOpen ? "Close the side pane" : "Open the side pane"}
		data-tip-key={"mod+\\"}
	>
		<PanelGlyph dir={paneOpen ? "hide" : "show"} edge="right" />
	</button>
{/snippet}

<!-- The name in the air: its item's icon and name on a small pill under
     the pointer. -->
{#if liftedHere && dndManager.lifted}
	{@const glyph = tabGlyph(tab)}
	<div class="name-pill" use:portal style:left="{dndManager.lifted.x}px" style:top="{dndManager.lifted.y}px" aria-hidden="true">
		{#if isEmoji(glyph)}<span class="name-pill-emoji">{glyph}</span>{:else}<Icon icon={glyph} width="14" />{/if}
		<span class="name-pill-text">{name}</span>
	</div>
{/if}

<style>
	/* The main header is the window's top row, as tall as the sidebar's
	   first row and the side pane's strip (`MAIN_HEADER_PX`), with a rule
	   under it. The side toolbar is a shorter row under the strip. */
	.action-toolbar {
		container-type: inline-size;
		container-name: actiontoolbar;
		--bar-h: var(--main-header-h, 48px);
		flex: none;
		display: flex;
		align-items: center;
		gap: 12px;
		height: var(--bar-h);
		padding: 0 12px;
		border-bottom: 1px solid var(--color-border);
		/* How strongly the bar's contents show. Every child takes it, the
		   page's name included, so they fade as one. */
		--bar-ink: 1;
		transition: border-bottom-color var(--motion-layout) var(--ease-premium);
	}

	.action-toolbar.side {
		--bar-h: 36px;
		gap: 2px;
		padding: 0 8px;
	}

	/* A new chat draws no rule, so its picture meets the window's edge. */
	.action-toolbar.bare {
		border-bottom-color: transparent;
	}

	/* Over a cover the bar takes no room and draws no rule, so the picture
	   starts at the pane's top edge and shows through the bar. Once the
	   view scrolls the bar takes the page's color and its rule, since text
	   passes under it. */
	.action-toolbar.over {
		position: relative;
		z-index: 2;
		margin-bottom: calc(-1 * var(--bar-h));
		border-bottom-color: transparent;
		transition:
			border-bottom-color var(--motion-layout) var(--ease-premium),
			background-color var(--motion-layout) var(--ease-premium);
	}

	.action-toolbar.over.scrolled {
		background-color: var(--color-page);
		border-bottom-color: var(--color-border);
	}

	/* The bar of the pane you are not in keeps its layout and goes quiet:
	   everything on it fades together, the way a Mac window behind another
	   greys its title. Pointing at it brings the ink back, since a click
	   there still works. */
	.action-toolbar > * {
		opacity: var(--bar-ink);
		transition: opacity var(--motion-layout) var(--ease-premium);
	}

	.action-toolbar.idle {
		--bar-ink: 0.4;
	}

	.action-toolbar.idle:hover {
		--bar-ink: 1;
	}

	.action-toolbar.idle:hover > * {
		transition-duration: var(--motion-hover-in);
	}

	.lead,
	.history {
		display: flex;
		align-items: center;
		gap: 4px;
		flex: none;
	}

	.start {
		display: flex;
		align-items: center;
		gap: 12px;
		flex: none;
	}

	/* The lights' room opens and closes with the sidebar, on its clock, so
	   the header's icons and the sidebar's edge finish together. */
	.lead {
		transition: padding-left var(--motion-sidebar) var(--ease-sidebar);
	}

	/* A web page's header: the line of its load runs along the rule
	   (WebBar's .progress-rail). */
	.action-toolbar.web {
		position: relative;
	}

	/* A web page's address in the bar's middle; Reload sits as close to
	   Forward as Forward does to Back. */
	.page-address {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		height: 100%;
		margin-left: -8px;
	}

	/* The page's name: the bar's middle, after its project. */
	.page-name {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 2px;
		height: 32px;
		font-size: 13px;
	}

	.page-name :global(.crumb-sep) {
		flex: none;
		color: var(--color-foreground-muted);
	}

	/* The side toolbar's status: a line of text after Back and Forward. */
	.side-status {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		margin-left: 8px;
	}

	.side-status .status {
		height: 24px;
		padding: 0;
		margin-right: 0;
		font-size: 12.5px;
	}

	.side-status .status.runnable {
		padding: 0 6px;
		margin-left: -6px;
	}

	/* A long name fades over its last 24px, as a tab's does. */
	.name {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		max-width: 100%;
		height: 24px;
		padding: 0 6px;
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		font: inherit;
		font-weight: 400;
		color: var(--color-foreground);
		white-space: nowrap;
	}

	.name-text {
		min-width: 0;
		overflow: hidden;
	}

	.name:global(.clipped) .name-text {
		mask-image: linear-gradient(to right, black calc(100% - 24px), transparent);
	}

	.name.renamable {
		cursor: text;
	}

	/* A press on the name may become a drag, so it selects no text. */
	.page-name .name {
		-webkit-user-select: none;
		user-select: none;
	}

	/* Lifted, the name dims in place while its pill follows the pointer
	   (design.md, Drag and drop). */
	.page-name .name:not(.crumb) {
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.name.lifted {
		opacity: var(--drag-source-opacity);
		transition-duration: var(--motion-hover-in);
	}

	/* The pill a dragged name leaves the header as: lifted off the window
	   as a dragged side tab is (WindowTabBar's .tab-lifted), small, and
	   just below and right of the pointer so the pointer still sees what
	   it is over. */
	.name-pill {
		position: fixed;
		z-index: var(--z-tooltip);
		display: flex;
		align-items: center;
		gap: 6px;
		max-width: 240px;
		height: 28px;
		padding: 0 12px;
		border-radius: var(--radius-lg);
		background: var(--color-page);
		/* design-ok: a dragged name floats above the window; the shadow is its lift */
		box-shadow: inset 0 0 0 1px var(--card-edge), 0 10px 24px -8px rgb(0 0 0 / 0.28), 0 2px 6px -2px rgb(0 0 0 / 0.12);
		color: var(--color-foreground);
		font-size: 13px;
		white-space: nowrap;
		pointer-events: none;
		transform: translate(10px, 10px) rotate(-2deg);
	}

	.name-pill-text {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	/* The project before the name is a way there, in a quieter ink. */
	.name.crumb {
		flex: 0 1 auto;
		max-width: 40%;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}

	.name.crumb:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}

	.name.crumb:active {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}

	/* A name that switches its page (the Inbox's views) is a button with a
	   chevron, and stays lit while its menu is open. */
	.name.choices {
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	.name.choices :global(.name-chev) {
		flex: none;
		color: var(--color-foreground-muted);
	}

	.name.choices:hover,
	.name.choices.open {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}

	.name.choices:active {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}

	/* The name as a field, in the same look as a renaming tab or sidebar
	   row (app.css). It keeps the name's type and padding, and the sizer
	   keeps it as wide as the name, so nothing jumps when it opens. The
	   sizer's hidden copy takes the same padding and weight. */
	.name-field {
		flex: none;
		max-width: 100%;
	}

	.name-field::after {
		padding: 0 6px;
		font-weight: 400;
	}

	.name.rename {
		min-width: 4ch;
		max-width: none;
		background: var(--rename-fill);
		caret-color: var(--color-primary);
		outline: 1px solid var(--rename-edge);
		outline-offset: -1px;
	}

	.actions {
		display: flex;
		align-items: center;
		gap: 4px;
		flex: none;
		max-width: 50%;
	}

	/* The page's state, or where its work runs. Quiet: it is read, not
	   pressed, unless it carries an action. */
	.status {
		display: flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		height: 28px;
		padding: 0 8px;
		margin-right: 4px;
		border: none;
		border-radius: var(--radius-full);
		background: transparent;
		font: inherit;
		font-size: 12px;
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}

	.status-label {
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.status.runnable {
		cursor: pointer;
	}

	.status.runnable:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}

	.status.error {
		color: var(--color-error);
	}

	/* A narrow pane keeps the mark's icon and drops its words. */
	@container actiontoolbar (max-width: 420px) {
		.status-label {
			display: none;
		}
	}

	/* A view's own controls: their own sizes, on the toolbar's centre line,
	   and the toolbar's text size for any that inherit it. */
	.controls {
		position: relative;
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		font-size: 13px;
		margin-right: 4px;
	}

	.action {
		display: flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 28px;
		height: 28px;
		padding: 0;
		border: none;
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--on-scene-muted, var(--color-foreground-muted));
		font-size: 16px;
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	/* Hover comes on fast and goes off slow; a press fills at once, and a
	   square button sinks to 94% and springs back (design.md, Motion). */
	.action:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--on-scene, var(--color-foreground));
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	.action:active:not(:disabled) {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}

	/* A labelled action is wide, and a wide control that shrank would
	   wobble: it takes the fill only. */
	.action:not(.primary):active:not(:disabled) {
		transform: scale(var(--press-scale));
	}

	.action.primary {
		color: var(--color-primary);
		width: auto;
		gap: 4px;
		padding: 0 8px;
	}

	.action-label {
		font-size: 12px;
		white-space: nowrap;
	}

	/* The primary action keeps its label while the pane has room for it. */
	@container actiontoolbar (max-width: 520px) {
		.action-label {
			display: none;
		}
		.action.primary {
			width: 28px;
			padding: 0;
		}
	}

	/* A toggle that's on reads as held down, not as merely hovered. */
	.action.toggled {
		background: var(--active-bg);
		color: var(--color-foreground);
	}

	.action:disabled {
		opacity: 0.4;
		cursor: default;
	}

	/* Keep the fill, drop the sink. */
	@media (prefers-reduced-motion: reduce) {
		.action,
		.action-toolbar.over,
		.lead,
		.name.crumb,
		.name.choices {
			transition: none;
		}
		.action:active:not(:disabled) {
			transform: none;
		}
	}
</style>
