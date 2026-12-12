<script lang="ts">
	/**
	 * Back and Forward without the toolbar, in the Mac app: a two-finger
	 * swipe, the mouse's side buttons, and ⌘[ / ⌘]. Each acts on the
	 * surface under the pointer (the main view or the side pane), or for the
	 * keys the focused one.
	 *
	 * During a swipe a round arrow slides in from the pane's edge and follows
	 * the fingers. At the commit distance it fills in, and letting go there
	 * moves the pane. With nowhere to go it comes in partway, stays unfilled
	 * and slides back. The Mac app sends the swipe's phases
	 * (src-tauri/src/swipe_nav.rs); the rules are in $lib/tabs/swipeNav.
	 *
	 * In a browser tab the browser does all of this itself, so nothing here runs.
	 */
	import { onMount } from "svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { windowShellStore, type Surface } from "$lib/stores/window-shell.svelte";
	import { isMacOS, isTauri } from "$lib/utils/platform";
	import {
		mouseButtonDir,
		scrollsSideways,
		shortcutDir,
		swipeAxis,
		swipeProgress,
		type SwipeDir,
	} from "$lib/tabs/swipeNav";

	type Swipe = { phase: "begin" | "move" | "end" | "cancel"; dx: number; dy: number };
	type Box = { left: number; top: number; width: number; height: number };

	/** The arrow's diameter, and how far past the pane's edge it travels. */
	const SIZE = 36;
	const INSET = 16;
	/** With nowhere to go the arrow comes this much of the way in. */
	const STUCK = 0.4;
	/** A swipe whose end never arrives is let go after this long. */
	const STALE_MS = 600;

	let { container }: { container: HTMLElement | null } = $props();

	// The pointer's last place. A swipe moves no pointer, so this is where it is.
	let pointerX = 0;
	let pointerY = 0;

	/** The swipe in progress: undecided, left to scrolling, or going a way. */
	let decided: SwipeDir | "scroll" | null = null;
	let startEl: Element | null = null;
	let staleTimer: ReturnType<typeof setTimeout> | undefined;

	let dir = $state<SwipeDir>("back");
	let pane = $state<Surface>("main");
	let box = $state<Box | null>(null);
	let able = $state(false);
	let progress = $state(0);
	/** Tracking follows the fingers with no easing; letting go eases. */
	let tracking = $state(false);
	let shown = $state(false);

	const ready = $derived(able && progress >= 1);
	const travel = $derived(
		shown ? (able ? progress : Math.min(progress, STUCK)) * (SIZE + INSET) : 0,
	);

	function paneAt(el: Element | null): { pane: Surface; box: Box } | null {
		const slot = el?.closest<HTMLElement>(".tab-slot[data-active]");
		if (!slot || !container) return null;
		const surface: Surface = slot.dataset.side === "right" ? "side" : "main";
		const r = slot.getBoundingClientRect();
		const c = container.getBoundingClientRect();
		return { pane: surface, box: { left: r.left - c.left, top: r.top - c.top, width: r.width, height: r.height } };
	}

	function can(p: Surface, d: SwipeDir): boolean {
		return d === "back" ? windowShellStore.canGoBack(p) : windowShellStore.canGoForward(p);
	}

	function go(p: Surface, d: SwipeDir) {
		if (d === "back") windowShellStore.goBack(p);
		else windowShellStore.goForward(p);
	}

	function letGo() {
		clearTimeout(staleTimer);
		decided = null;
		startEl = null;
		tracking = false;
		shown = false;
	}

	function onSwipe(s: Swipe) {
		clearTimeout(staleTimer);
		if (s.phase === "begin") {
			letGo();
			startEl = document.elementFromPoint(pointerX, pointerY);
			return;
		}
		if (s.phase === "end" || s.phase === "cancel") {
			if (s.phase === "end" && decided !== null && decided !== "scroll" && ready) go(pane, dir);
			letGo();
			return;
		}

		if (decided === null) {
			const axis = swipeAxis(s.dx, s.dy);
			if (axis === null) return;
			const at = axis === "scroll" || scrollsSideways(startEl, axis) ? null : paneAt(startEl);
			if (!at || axis === "scroll") {
				decided = "scroll";
				return;
			}
			decided = axis;
			dir = axis;
			pane = at.pane;
			box = at.box;
			able = can(at.pane, axis);
			tracking = true;
			shown = true;
		}
		if (decided === "scroll") return;
		progress = swipeProgress(dir, s.dx);
		staleTimer = setTimeout(letGo, STALE_MS);
	}

	function onPointer(e: PointerEvent | WheelEvent) {
		pointerX = e.clientX;
		pointerY = e.clientY;
	}

	function onMouseUp(e: MouseEvent) {
		const d = mouseButtonDir(e.button);
		if (!d) return;
		const at = paneAt(document.elementFromPoint(e.clientX, e.clientY));
		if (!at) return;
		e.preventDefault();
		if (can(at.pane, d)) go(at.pane, d);
	}

	function onKey(e: KeyboardEvent) {
		const d = shortcutDir(e);
		if (!d) return;
		const p = windowShellStore.focus;
		e.preventDefault();
		if (can(p, d)) go(p, d);
	}

	onMount(() => {
		if (!isTauri || !isMacOS) return;
		let off: (() => void) | undefined;
		let gone = false;
		void import("@tauri-apps/api/event").then(({ listen }) =>
			listen<Swipe>("swipe:nav", (e) => onSwipe(e.payload)).then((f) => {
				if (gone) f();
				else off = f;
			}),
		);
		const opts = { capture: true, passive: true } as const;
		window.addEventListener("pointermove", onPointer, opts);
		window.addEventListener("wheel", onPointer, opts);
		window.addEventListener("mouseup", onMouseUp);
		// Bubbling, so an editor that takes ⌘[ for itself goes first.
		window.addEventListener("keydown", onKey);
		return () => {
			gone = true;
			off?.();
			clearTimeout(staleTimer);
			window.removeEventListener("pointermove", onPointer, opts);
			window.removeEventListener("wheel", onPointer, opts);
			window.removeEventListener("mouseup", onMouseUp);
			window.removeEventListener("keydown", onKey);
		};
	});
</script>

{#if box}
	<div
		class="swipe-clip"
		style:left="{box.left}px"
		style:top="{box.top}px"
		style:width="{box.width}px"
		style:height="{box.height}px"
		aria-hidden="true"
	>
		<div
			class="swipe-arrow"
			class:forward={dir === "forward"}
			class:tracking
			class:ready
			style:--travel="{travel}px"
			style:opacity={shown ? Math.min(1, progress * 3) : 0}
		>
			<AtlasIcon name={dir === "back" ? "back" : "forward"} size={16} bare />
		</div>
	</div>
{/if}

<style>
	/* The pane's box, so the arrow comes out of this pane's edge and never
	   shows over the other pane or the gap between them. */
	.swipe-clip {
		position: absolute;
		overflow: hidden;
		pointer-events: none;
		z-index: 6;
	}

	.swipe-arrow {
		--size: 36px;
		position: absolute;
		top: calc(50% - var(--size) / 2);
		left: calc(-1 * var(--size));
		width: var(--size);
		height: var(--size);
		display: flex;
		align-items: center;
		justify-content: center;
		border-radius: 50%;
		border: 1px solid var(--card-edge);
		background-color: var(--color-page);
		color: var(--color-foreground-muted);
		transform: translateX(var(--travel));
		transition:
			transform var(--motion-release) var(--ease-premium),
			opacity var(--motion-release) var(--ease-premium),
			background-color var(--motion-hover-in) var(--ease-premium),
			border-color var(--motion-hover-in) var(--ease-premium),
			color var(--motion-hover-in) var(--ease-premium);
	}

	.swipe-arrow.forward {
		left: auto;
		right: calc(-1 * var(--size));
		transform: translateX(calc(-1 * var(--travel)));
	}

	/* While the fingers are down the arrow follows them exactly. */
	.swipe-arrow.tracking {
		transition:
			background-color var(--motion-hover-in) var(--ease-premium),
			border-color var(--motion-hover-in) var(--ease-premium),
			color var(--motion-hover-in) var(--ease-premium);
	}

	.swipe-arrow.ready {
		background-color: var(--color-primary);
		border-color: var(--color-primary);
		color: var(--color-page);
	}
</style>
