<script lang="ts">
	/**
	 * The phone shell: one window, a door bar along the bottom, and a menu
	 * under the left edge.
	 *
	 * The desktop shell keeps every open tab mounted and hides the inactive ones
	 * with `display: none`, so a tab's chat stream, Yjs document and sockets
	 * survive being switched away from. That trade is wrong on a phone: nothing
	 * off-screen is reachable, so the cost (memory, timers, WebSockets, a
	 * WKWebView holding N views' worth of DOM) buys nothing. Here exactly one
	 * view is mounted, and navigating replaces it.
	 *
	 * Two things move you around. The door bar (DoorBar) holds the places:
	 * Chat, Pages and the sidebar's doors. The menu (MobileDrawer) holds
	 * Recents and your projects, search, New and the server menu. Each is a
	 * root, so there is no back stack: a door
	 * returns you to its place's front, and the left-edge swipe opens the
	 * menu.
	 *
	 * The menu is a plane under the view. Opening it slides the view to the
	 * right as a sheet that shrinks a little and rounds its corners, and
	 * leaves a sliver of it showing (SLIVER_PX), so you can see the chat is
	 * still there. Tapping the sliver, or dragging left anywhere, brings the
	 * view back. The menu's content travels a third as far (the parallax
	 * below), so the two planes read as stacked.
	 *
	 * Glass buttons float over the view. The left one opens the menu, so it
	 * is the way out of any view and must exist everywhere. Beside it, a chat
	 * that is in a project names the project: the phone's title slot, and the
	 * way to the project's menu. A saved chat has its own menu on the right.
	 * Search is in the menu and a new chat is the Chat door, so the bar has
	 * neither.
	 */
	import { onMount } from "svelte";
	import { goto } from "$app/navigation";
	import Icon from "$lib/components/Icon.svelte";
	import Button from "$lib/components/Button.svelte";
	import TabContent from "$lib/components/tabs/TabContent.svelte";
	import DoorBar from "$lib/components/mobile/DoorBar.svelte";
	import ProjectChip from "$lib/components/ProjectChip.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { startNotificationTaps } from "$lib/tauri/notificationTaps";
	import { paneActions } from "$lib/stores/paneActions.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { reachability } from "$lib/stores/reachability.svelte";
	// Importing the keyboard store also starts its bridge, which keeps the
	// `--keyboard-inset` custom property current. The shell is the one
	// place that always loads on a phone, so the bridge is loaded here.
	import { keyboard } from "$lib/stores/keyboard.svelte";

	// The store folds itself to one window at boot; this catches the other way
	// in — a desktop browser dragged below the mobile breakpoint mid-session,
	// which is how this shell gets exercised without a phone.
	onMount(() => windowShellStore.collapseToSingleWindow());

	// A tapped notification opens its page, here because this shell is what
	// is up once the phone can show one (notificationTaps.ts).
	onMount(() => void startNotificationTaps());

	const tab = $derived(windowShellStore.focusedTab);
	const open = $derived(mobileLayout.drawerOpen);

	/** How much of the view stays showing beside the open menu. */
	const SLIVER_PX = 78;
	/** How far the sheet shrinks when the menu is fully open. */
	const SHEET_SHRINK = 0.08;
	/** The sheet's corner radius when the menu is fully open. */
	const SHEET_RADIUS_PX = 28;

	// The view travels the window's width less the sliver. While you search
	// (mobileLayout.searchOpen) the menu has the whole width, so the view
	// travels all the way off, shadow included.
	let width = $state(typeof window === "undefined" ? 390 : window.innerWidth);
	const searching = $derived(mobileLayout.searchOpen);
	/** Past the edge by more than the sheet's shadow reaches, so none of it shows. */
	const OFFSCREEN_PX = 44;
	const travel = $derived(Math.max(0, searching ? width + OFFSCREEN_PX : width - SLIVER_PX));
	onMount(() => {
		const onResize = () => (width = window.innerWidth);
		onResize();
		window.addEventListener("resize", onResize);
		return () => window.removeEventListener("resize", onResize);
	});

	// ── The drawer gesture ───────────────────────────────────────────────────
	// One tracker serves both directions: from the left edge while closed it
	// opens, from anywhere while open it closes (the menu's list scrolls
	// vertically, and the same intent test that keeps vertical scrolls from
	// opening keeps them from closing). The offset follows the finger; release commits by position or
	// by flick, whichever the finger declared louder.
	const EDGE_PX = 28; // how close to the left edge an opening touch must start
	const INTENT_PX = 8; // travel before the gesture commits to horizontal
	const FLICK_PX_PER_MS = 0.35; // release speed that overrides position

	let dragX = $state(0); // viewport offset while a drag is in flight
	let dragging = $state(false);
	let tracking = false;
	let startX = 0;
	let startY = 0;
	let startOffset = 0; // where the viewport sat when the touch began
	let lastX = 0;
	let lastT = 0;
	let velocity = 0; // px/ms, rightward positive
	let viewportEl = $state<HTMLElement | null>(null);

	/**
	 * Where the viewport actually IS, not where its state says it is going.
	 * During the settle animation the two differ, and a grab must catch the
	 * plane at its painted position — starting the drag from the resting
	 * offset instead is the visible snap that separates a native drawer from
	 * a web one.
	 */
	function paintedOffset(): number {
		if (!viewportEl) return open ? travel : 0;
		const t = getComputedStyle(viewportEl).transform;
		if (t === "none") return 0;
		return new DOMMatrixReadOnly(t).m41;
	}

	/** Is the touch inside something that scrolls sideways itself? */
	function inHorizontalScroller(target: EventTarget | null): boolean {
		let el = target instanceof Element ? target : null;
		while (el && !el.classList.contains("single-window")) {
			if (el.scrollWidth > el.clientWidth + 2) {
				const ox = getComputedStyle(el).overflowX;
				if (ox === "auto" || ox === "scroll") return true;
			}
			el = el.parentElement;
		}
		return false;
	}

	function onPointerDown(e: PointerEvent) {
		if (e.pointerType === "mouse") return;
		const painted = paintedOffset();
		const midFlight = painted > 0.5 && painted < travel - 0.5;
		if (!midFlight && !open) {
			if (e.clientX > EDGE_PX) return;
			// A wide table, a code block, the activity heatmap: dragging one of
			// those sideways is the user scrolling it, not opening the drawer.
			if (inHorizontalScroller(e.target)) return;
		}
		tracking = true;
		startX = e.clientX;
		startY = e.clientY;
		startOffset = midFlight ? painted : open ? travel : 0;
		lastX = e.clientX;
		lastT = e.timeStamp;
		velocity = 0;
		// Mid-settle, the plane is already moving: the grab IS the gesture, so
		// it skips the intent gate and freezes the plane under the finger.
		if (midFlight) {
			dragging = true;
			dragX = painted;
		}
	}

	function onPointerMove(e: PointerEvent) {
		if (!tracking) return;
		const dx = e.clientX - startX;
		const dy = e.clientY - startY;
		if (!dragging) {
			if (Math.abs(dy) > Math.abs(dx)) {
				tracking = false; // vertical: it's a scroll, let it go
				return;
			}
			if (Math.abs(dx) < INTENT_PX) return;
			dragging = true;
			dragX = startOffset;
		}
		const dt = e.timeStamp - lastT;
		if (dt > 0) velocity = (e.clientX - lastX) / dt;
		lastX = e.clientX;
		lastT = e.timeStamp;
		dragX = Math.max(0, Math.min(travel, startOffset + dx));
	}

	function endDrag() {
		if (!tracking) return;
		const wasDragging = dragging;
		tracking = false;
		dragging = false;
		if (!wasDragging) return;
		// A flick states a direction; a slow release states a position.
		let shouldOpen: boolean;
		if (Math.abs(velocity) > FLICK_PX_PER_MS) {
			shouldOpen = velocity > 0;
		} else {
			shouldOpen = dragX > travel / 2;
		}
		dragX = 0;
		if (shouldOpen) mobileLayout.openDrawer();
		else mobileLayout.closeDrawer();
	}

	// Resting offset comes from state; a drag in flight overrides it.
	const offset = $derived(dragging ? dragX : open ? travel : 0);
	/** How far open the menu is, from 0 to 1. The sheet's size and corners follow it. */
	const progress = $derived(travel > 0 ? offset / travel : 0);

	// The door bar leaves while the keyboard is up, so the composer sits on
	// the keys. What it takes from the bottom of a view is published on the
	// root as --shell-dock-inset, because the composer's menus
	// render outside this element. --drawer-sliver is there for the same
	// reason: the menu's add button draws on the body. --shell-dock-height is
	// the bar's height whether or not it shows, for things that must stay put
	// on the screen while the keyboard comes and goes (home's painting).
	// The bar is 48px, and 8px of air above it.
	const DOCK_HEIGHT = "calc(56px + max(12px, env(safe-area-inset-bottom) - 12px))";
	const docked = $derived(!keyboard.open);
	$effect(() => {
		const root = document.documentElement;
		root.style.setProperty("--shell-dock-height", DOCK_HEIGHT);
		root.style.setProperty("--shell-dock-inset", docked ? DOCK_HEIGHT : "0px");
		root.style.setProperty("--drawer-sliver", `${SLIVER_PX}px`);
		return () => {
			root.style.removeProperty("--shell-dock-height");
			root.style.removeProperty("--shell-dock-inset");
			root.style.removeProperty("--drawer-sliver");
		};
	});

	// Parked (closed, settled) the drawer is INVISIBLE — belt to the z-order's
	// suspenders, so no engine quirk can ever show it bleeding through the
	// chat. Driven by a timer, not a CSS visibility transition: flipping
	// `visibility` in the same frame as the transform cancels the settle
	// animation outright, so the hide waits for the settle in JS instead.
	let parked = $state(!mobileLayout.drawerOpen);
	$effect(() => {
		if (open || dragging) {
			parked = false;
			return;
		}
		const t = setTimeout(() => (parked = true), 360);
		return () => clearTimeout(t);
	});
	// The drawer travels a third of the viewport's journey, arriving at 0 as
	// the viewport clears — the classic under-plane parallax. Negative while
	// anything is still covering it.
	const drawerShift = $derived((offset - travel) * 0.3);

	const chrome = $derived(mobileLayout.chatChrome);
	/** The open page's own controls, from views that hand them to the phone's bar (`usePageActions` with `phone`). */
	const controls = $derived(paneActions.snippetsFor(tab?.id));
	/** Where the open view lives, from views that say it (`usePhoneTitle`): a page's projects. */
	const viewTitle = $derived(paneActions.titleFor(tab?.id));
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="single-window"
	onpointerdown={onPointerDown}
	onpointermove={onPointerMove}
	onpointerup={endDrag}
	onpointercancel={endDrag}
>
	<!-- The under-plane, as wide as the window less the sliver. Parked and
	     settled, it is also invisible: see the `parked` state. -->
	<div
		class="drawer-slot"
		class:dragging
		class:parked
		style:right="{searching ? 0 : SLIVER_PX}px"
		style:transform="translateX({drawerShift}px)"
		inert={!open && !dragging}
	>
		<!-- Loaded right after the first paint: it is off screen until it
		     opens, so the first screen does not wait for it. -->
		{#await import("$lib/components/mobile/MobileDrawer.svelte") then { default: MobileDrawer }}
			<MobileDrawer />
		{/await}
	</div>

	<!-- One view. Not one of many with the rest hidden — one. -->
	<div
		class="viewport"
		class:dragging
		class:offset={offset > 0}
		style:transform={offset ? `translateX(${offset}px) scale(${1 - SHEET_SHRINK * progress})` : undefined}
		style:border-radius={offset ? `${SHEET_RADIUS_PX * progress}px` : undefined}
		inert={open}
		bind:this={viewportEl}
	>
		<!-- Glass buttons over the view, so the page scrolls under them: the
		     menu on the left, the chat's project beside it, and the chat's own
		     menu on the right. -->
		{#if chrome && !chrome.empty}
			<div class="bar-fade" aria-hidden="true"></div>
		{/if}
		<header class="topbar">
			<!-- The ∴ opens the drawer, the way the mark opens the desktop's rail. -->
			<button class="bar-btn lq" onclick={() => mobileLayout.openDrawer()} aria-label="Recents and projects">
				<svg viewBox="0 0 12 10.5" width="16" height="14" fill="currentColor" aria-hidden="true">
					<circle cx="6" cy="2.4" r="1.5" />
					<circle cx="2.6" cy="8.1" r="1.5" />
					<circle cx="9.4" cy="8.1" r="1.5" />
				</svg>
			</button>
			{#if chrome?.project}
				<!-- A tap is the project's menu (open it, move the chat, take it
				     out); there is no right-click here. -->
				<div class="bar-title lq">
					<ProjectChip
						bar
						project={chrome.project}
						title={`${chrome.project.name}: project options`}
						onclick={(e) => chrome?.showProjectMenu?.(e)}
					/>
				</div>
			{:else if viewTitle}
				<div class="bar-title lq">
					{@render viewTitle()}
				</div>
			{/if}
			<!-- The page's own controls, at the bar's right end. -->
			{#if controls.length > 0}
				<div class="bar-controls lq">
					{#each controls as control, i (i)}
						{@render control()}
					{/each}
				</div>
			{/if}
			<!-- Search is in the menu and a new chat is the Chat door, so the
			     bar's right side holds only the open chat's own menu. -->
			{#if chrome?.showChatMenu}
				<div class="bar-group" class:alone={!chrome?.project}>
					<button class="bar-btn lq" onclick={(e) => chrome?.showChatMenu?.(e)} aria-haspopup="menu" aria-label="Chat options">
						<Icon icon="mynaui:dots" width={20} />
					</button>
				</div>
			{/if}
		</header>

		{#if reachability.unreachable}
			<!-- The failure state is the home screen now, so it gets a designed
			     answer: what's wrong, and the door to the diagnosis. Calm, not
			     red — the box being asleep is an ordinary morning, not an alarm.
			     The door is /reconnect (2026-09-28), which tells this phone
			     being offline from the server being off, refused, or moved. -->
			<div class="unreachable" role="status">
				<span class="unreachable-text">Can't reach your server</span>
				<Button variant="secondary" class="unreachable-door" onclick={() => void goto("/reconnect")}>Fix it</Button>
			</div>
		{/if}

		<div class="view" class:under-bar={!chrome}>
			{#if tab}
				<TabContent {tab} active={true} />
			{/if}
		</div>

		{#if docked}
			<DoorBar />
		{/if}
	</div>

	{#if open && !searching}
		<!-- The sliver of the view beside the open menu. The view under it is
		     inert, so this takes the tap that brings it back. It stays while a
		     drag is in flight: a touch keeps sending its moves to the element
		     it started on, and a drag that starts here would lose its end if
		     the element left mid-gesture. -->
		<button
			class="sliver"
			style:width="{SLIVER_PX}px"
			onclick={() => mobileLayout.closeDrawer()}
			aria-label="Back to what you had open"
		></button>
	{/if}
</div>

<style>
	/* Not `.mobile-shell` — the app shell in `(app)/+layout.svelte` already
	   owns that name, and two elements answering to it is a trap for anything
	   reaching in from outside Svelte's scoped styles. */
	.single-window {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
		position: relative;
		overflow: hidden;
		/* The desk the sheet lies on, and the menu's ground. */
		background-color: var(--desk);
		/* The two planes' stacking resolves in here and nowhere else. */
		isolation: isolate;
	}

	.drawer-slot {
		position: absolute;
		inset: 0;
		z-index: 0;
	}

	.viewport {
		position: relative;
		z-index: 1; /* above the drawer slot */
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
		overflow: hidden;
		/* Opaque on its own, the page like the desktop's main card: the menu
		   sits beneath this plane, and a transparent viewport would show it
		   through the chat at rest. */
		background-color: var(--color-page);
		/* The sheet shrinks toward its left edge, so its travel is the
		   translate alone. */
		transform-origin: left center;
	}

	/* Over the sliver, above both planes. */
	.sliver {
		position: absolute;
		top: 0;
		right: 0;
		bottom: 0;
		z-index: 2;
		border: 0;
		background: transparent;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}

	/* The moving plane casts on the one it exposes. Only while displaced — a
	   permanent shadow on the resting viewport would read as a seam. */
	.viewport.offset {
		box-shadow: -12px 0 32px rgb(0 0 0 / 0.18);
	}

	/* The drag follows the finger; the release snaps. Both planes share one
	   clock so the parallax holds through the settle, not just the drag. */
	.viewport:not(.dragging),
	.drawer-slot:not(.dragging) {
		transition:
			transform 0.3s cubic-bezier(0.32, 0.72, 0, 1),
			border-radius 0.3s cubic-bezier(0.32, 0.72, 0, 1);
	}

	/* Applied by the `parked` timer, 360ms after the close settles. */
	.drawer-slot.parked {
		visibility: hidden;
	}

	/* Floats over the view: the page, and the painting on an empty chat,
	   run up under the pills. The view tells its scrollers how much room the
	   bar takes through --shell-bar-inset. */
	.topbar {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		z-index: 2;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0;
		height: 48px;
		margin: 8px 12px 0;
		pointer-events: none;
	}
	.topbar > :global(*) {
		pointer-events: auto;
	}

	/* Beside the ∴, like the desktop's breadcrumb, so it never runs into the
	   buttons on the right however long the name is. */
	.bar-title {
		flex: 0 1 auto;
		min-width: 0;
		display: flex;
		align-items: center;
		height: 40px;
		/* 8px from the ∴; the auto right margin keeps it at the left. */
		margin-block: 2px;
		margin-inline: 6px auto;
		padding: 0 8px;
		border-radius: var(--radius-lg);
		overflow: hidden;
	}

	/* Under a saved chat the page fades out behind the bar, so reply text
	   does not show through the glass. */
	.bar-fade {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		z-index: 2;
		height: 88px;
		background: linear-gradient(var(--color-page) 50%, transparent);
		pointer-events: none;
	}

	/* Calm and factual: a strip, not a dialog. Warm-muted, never red — see the
	   comment at the render site. */
	.unreachable {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		min-height: 36px;
		margin: 68px 10px 6px;
		padding: 4px 6px 4px 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: color-mix(in srgb, var(--wash-ink) 4%, transparent);
	}

	.unreachable-text {
		font-size: 13px;
		color: var(--color-foreground-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.unreachable :global(.unreachable-door) {
		flex: none;
	}

	/* 44px of button, the size the phone's targets have. */
	.bar-btn {
		display: flex;
		align-items: center;
		justify-content: center;
		width: 44px;
		height: 44px;
		margin: 2px;
		border: 0;
		border-radius: var(--radius-xl);
		color: var(--color-foreground);
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}

	.bar-group {
		flex: none;
		display: flex;
	}

	/* A page's controls, in one glass piece at the bar's right end. They
	   are the page's own buttons (IconButton and the like) at the touch
	   size, so the piece only spaces and frames them. */
	.bar-controls {
		flex: none;
		display: flex;
		align-items: center;
		height: 44px;
		margin-left: auto;
		padding: 0 4px;
		border-radius: var(--radius-xl);
	}
	.bar-controls + .bar-group.alone {
		margin-left: 0;
	}
	.bar-group.alone {
		margin-left: auto;
	}

	/* The press: a quick shrink under the finger and a spring back. */
	.bar-btn {
		transition: transform 0.32s cubic-bezier(0.34, 1.56, 0.64, 1);
	}
	.bar-btn:active {
		transform: scale(var(--press-scale));
		transition-duration: 0.08s;
	}
	@media (prefers-reduced-motion: reduce) {
		.bar-btn,
		.bar-btn:active {
			transition: none;
			transform: none;
		}
	}

	.view {
		--shell-bar-inset: 56px;
		position: relative;
		flex: 1;
		min-height: 0;
		overflow: hidden;
	}

	/* A view that is not a chat has no idea the bar floats over it, so its
	   content starts below the bar. A chat pads its own transcript instead, so
	   the page can scroll under the glass. */
	/* Every page pads its own top by 32 to 40px, so the content box
	   starts 20px up under the bar's foot. A page's title then sits under
	   the ∴ like a chat's headline, with no empty band above it. */
	.view.under-bar > :global(.tab-content) {
		top: calc(var(--shell-bar-inset) - 20px);
		/* It ends above the door bar. A chat runs to the bottom edge and
		   seats its own composer above the bar instead. */
		bottom: var(--shell-dock-inset, 0px);
	}

	@media (prefers-reduced-motion: reduce) {
		.viewport:not(.dragging),
		.drawer-slot:not(.dragging) {
			transition-duration: 0.12s;
			transition-timing-function: ease;
		}
	}
</style>
