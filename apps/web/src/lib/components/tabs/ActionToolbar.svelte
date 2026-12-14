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
	 * icon that shows the sidebar come first. The header names nothing, as a
	 * chat app's does not: the page names itself at its top, and its row is
	 * lit in Recents. The middle is empty and moves the window in the Mac
	 * app. The right end holds the page's status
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
	import { identityOf } from "$lib/refs/identity.svelte";
	import type { Tab } from "$lib/tabs/types";
	import { webPageId, webPages } from "$lib/stores/webPages.svelte";
	import { tintOf } from "$lib/tabs/pageTint";
	import { pinBarShown } from "$lib/pins/pinView";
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
	/** In tabs on top, a web page's header takes the page's own color, as
	 *  its tab above does (TabRow's `joined`), so the two read as one. */
	const tint = $derived(
		sidebarState.tabsShown && surface === "main" && !onPicture && web ? tintOf(web.color) : null,
	);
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

	/** The page's name as its tab shows it, for Pin. */
	const title = $derived(identityOf(tab.route, { title: tab.label, icon: null, color: null }).title);

	/** The page opens on a cover drawn under the bar (`CrumbPath.overCover`).
	 *  With the pins bar under it (PinBar), the bar stands above the cover
	 *  with the pins, since the pins bar takes room. */
	const pinsUnder = $derived(pinBarShown(tab.id));
	const over = $derived(!!paneActions.crumbsFor(tab.id)?.overCover && !pinsUnder);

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
	 * timing (themes.css, --motion-sidebar), so Back and Forward slide
	 * aside instead of jumping.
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
	class:tinted={!!tint}
	class:above-pins={pinsUnder}
	style:--tint-paper={tint?.paper}
	style:--tint-ink={tint?.ink}
	style:--tint-muted={tint?.muted}
	style:--tint-hover={tint?.hover}
	style:--tint-press={tint?.press}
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
		<div class="spacer" data-tauri-drag-region></div>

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
		/* How strongly the bar's contents show. Every child takes it, so
		   they fade as one. */
		--bar-ink: 1;
		/* A web page's color (`.tinted`) fades in, out and between pages on
		   the same clock as its tab (TabRow). */
		transition:
			border-bottom-color var(--motion-layout) var(--ease-premium),
			background-color var(--motion-layout) var(--ease-premium);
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

	/* A web page's own color (`tint`). The bar keeps the app's colors on
	   itself and hands the page's ink to what stands on it, so the address
	   box's list, which floats over the page, can take the app's back. */
	.action-toolbar.tinted {
		--app-foreground: var(--color-foreground);
		--app-foreground-muted: var(--color-foreground-muted);
		--app-foreground-subtle: var(--color-foreground-subtle);
		--app-hover-bg: var(--hover-bg);
		--app-press-bg: var(--press-bg);
		--app-surface-elevated: var(--surface-elevated);
		background-color: var(--tint-paper);
		border-bottom-color: transparent;
	}

	/* The pins bar under the header draws the rule (PinBar). */
	.action-toolbar.above-pins {
		border-bottom-color: transparent;
	}

	.action-toolbar.tinted > * {
		--color-foreground: var(--tint-ink);
		--color-foreground-muted: var(--tint-muted);
		--color-foreground-subtle: var(--tint-muted);
		--hover-bg: var(--tint-hover);
		--press-bg: var(--tint-press);
		/* The address box and the site's questions are a wash of the ink. */
		--surface-elevated: var(--tint-hover);
	}

	/* The line of a page's load, in the ink, since the accent can vanish
	   into the page's color. */
	.action-toolbar.tinted :global(.progress-rail) {
		--color-primary: var(--tint-muted);
	}

	.action-toolbar.tinted :global(.suggest) {
		--color-foreground: var(--app-foreground);
		--color-foreground-muted: var(--app-foreground-muted);
		--color-foreground-subtle: var(--app-foreground-subtle);
		--hover-bg: var(--app-hover-bg);
		--press-bg: var(--app-press-bg);
		--surface-elevated: var(--app-surface-elevated);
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

	/* The bar's empty middle, which moves the window. */
	.spacer {
		flex: 1;
		min-width: 0;
		height: 100%;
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
		.lead {
			transition: none;
		}
		.action:active:not(:disabled) {
			transform: none;
		}
	}
</style>
