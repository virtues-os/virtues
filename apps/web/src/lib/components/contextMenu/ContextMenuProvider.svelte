<script lang="ts">
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import ContextMenuItem from './ContextMenuItem.svelte';
	import { glide, MENU_GLIDE } from '$lib/actions/glide';
	import ContextMenuSubmenu from './ContextMenuSubmenu.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { onMount, onDestroy } from 'svelte';
	import { useFloating } from '$lib/floating';
	import { listenForMenuKeys } from './keys';
	import { swallowLift } from './lift';
	import { fitMenu } from './fit';
	import { floatOut, originFor, release } from '$lib/utils/transitions';
	import { focusOwner, pointFocusAt, type PointedAt } from './activeDescendant';
	import type { Placement } from '@floating-ui/dom';
	import { aimingAt, type Point } from './aim';
	import { reducedMotion } from '$lib/stores/motion.svelte';

	let menuRef = $state<HTMLElement | null>(null);
	let backdropRef = $state<HTMLElement | null>(null);
	let menuRect = $state<DOMRect | null>(null);
	/** Where the menu grows from: the pointer, or the side facing its anchor. */
	let origin = $state('top left');
	let itemRects = $state<Map<string, DOMRect>>(new Map());
	/** The pointer's last two places, to tell a trip toward an open submenu from a move down the menu. */
	let pointerFrom: Point | null = null;
	let pointerAt: Point | null = null;
	function trackPointer(e: PointerEvent) {
		pointerFrom = pointerAt;
		pointerAt = { x: e.clientX, y: e.clientY };
	}
	/** Whether the pointer is on its way into the open submenu. */
	function headedForSubmenu(): boolean {
		const el = document.querySelector('[data-context-submenu]');
		if (!el || !pointerFrom || !pointerAt) return false;
		return aimingAt(pointerFrom, pointerAt, el.getBoundingClientRect());
	}

	// Use the new floating hook for smart positioning
	const floating = useFloating(
		() => contextMenu.anchor,
		() => menuRef,
		() => null,
		{
			// A menu beside its anchor (the sidebar's Create and Go to) opens on
			// the side it asked for. Every other menu opens at bottom-start.
			// TODO(2026-12-12): migrate the callers that ask for bottom-end or
			// a top placement; each needs a look, since they were drawn at
			// bottom-start until now.
			placement: () => (/^(right|left)/.test(contextMenu.placement) ? (contextMenu.placement as Placement) : 'bottom-start'),
			flip: true,
			shift: true,
			padding: 8,
			offset: 4
		}
	);

	// Once drawn: the menu's rect (for submenu positioning), and a menu with
	// no anchor fitted by its real size, which the store could only guess,
	// inside the window and above the software keyboard.
	$effect(() => {
		if (contextMenu.visible && menuRef) {
			// Shown again while it was still leaving, the menu is the same
			// element, and its exit had stopped it taking the pointer
			// (`floatOut`, `release`). A hover menu is often caught this way.
			menuRef.style.pointerEvents = '';
			if (backdropRef) backdropRef.style.pointerEvents = '';
			origin = 'top left';
			// Use requestAnimationFrame to wait for render
			requestAnimationFrame(() => {
				if (!menuRef) return;
				menuRect = menuRef.getBoundingClientRect();
				if (contextMenu.anchor) {
					origin = originFor(floating.state.placement);
					return;
				}
				// Its layout size: the opening animation scales the drawn one.
				const size = { width: menuRef.offsetWidth, height: menuRef.offsetHeight };
				const fitted = fitMenu(contextMenu.position, size);
				// Fitting can move the menu off the pointer (near an edge); it
				// still grows from the pointer.
				origin = `${contextMenu.position.x - fitted.x}px ${contextMenu.position.y - fitted.y}px`;
				if (fitted.x !== contextMenu.position.x || fitted.y !== contextMenu.position.y) {
					contextMenu.position = fitted;
				}
			});
		}
	});

	// The focus stays where it was while the menu is open (`keys.ts`): the
	// element holding it points at the menu and at the row the arrows reach,
	// so a screen reader reads each row as it is reached.
	const MENU_ID = 'context-menu';
	const rowId = (index: number) => `${MENU_ID}-row-${index}`;
	let pointed: PointedAt | null = null;
	$effect(() => {
		const visible = contextMenu.visible;
		const index = contextMenu.focusedIndex;
		// A menu opened by hover is not where the focus is headed.
		if (!visible || contextMenu.hoverOwned) {
			pointed?.release();
			pointed = null;
			return;
		}
		if (!pointed) {
			const owner = focusOwner();
			if (owner) pointed = pointFocusAt(owner, MENU_ID);
		}
		pointed?.highlight(index >= 0 ? rowId(index) : null);
	});

	// A menu opened by hover (`hoverOwned`) closes once the pointer has been
	// off its anchor, the menu and an open submenu for a moment. One check
	// against their boxes, since the backdrop lets the pointer through and
	// the row under it would otherwise have to hear every enter and leave.
	const HOVER_LEAVE_MS = 220;
	/** Slack around each box, which covers the gap between the anchor and the menu. */
	const HOVER_PAD_PX = 6;
	$effect(() => {
		if (!contextMenu.visible || !contextMenu.hoverOwned) return;
		let timer: ReturnType<typeof setTimeout> | null = null;
		const boxes = (): Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'>[] => {
			const a = contextMenu.anchor;
			const out = [...document.querySelectorAll('[data-context-submenu]')].map((el) => el.getBoundingClientRect());
			if (menuRef) out.push(menuRef.getBoundingClientRect());
			if (a) out.push(new DOMRect(a.x, a.y, a.width, a.height));
			return out;
		};
		const within = (x: number, y: number) =>
			boxes().some((b) => x >= b.left - HOVER_PAD_PX && x <= b.right + HOVER_PAD_PX && y >= b.top - HOVER_PAD_PX && y <= b.bottom + HOVER_PAD_PX);
		const stay = () => {
			if (timer) clearTimeout(timer);
			timer = null;
		};
		// Where the pointer last was. The anchor can change under a still
		// pointer (Create's menu becomes Go to's), so the timer asks again.
		let at = { x: -1, y: -1 };
		const moved = (e: PointerEvent) => {
			at = { x: e.clientX, y: e.clientY };
			if (within(at.x, at.y)) return stay();
			timer ??= setTimeout(() => {
				timer = null;
				if (!within(at.x, at.y)) contextMenu.hide();
			}, HOVER_LEAVE_MS);
		};
		// A press anywhere else closes it at once and still reaches what was pressed.
		const pressed = (e: PointerEvent) => {
			if (!within(e.clientX, e.clientY)) contextMenu.hide();
		};
		const left = () => contextMenu.hide();
		window.addEventListener('pointermove', moved, { passive: true });
		window.addEventListener('pointerdown', pressed, true);
		document.documentElement.addEventListener('pointerleave', left);
		return () => {
			stay();
			window.removeEventListener('pointermove', moved);
			window.removeEventListener('pointerdown', pressed, true);
			document.documentElement.removeEventListener('pointerleave', left);
		};
	});

	// Compute actual position to use - use floating position when anchor provided, fallback to store position
	const menuPosition = $derived.by(() => {
		if (contextMenu.anchor) {
			return floating.state;
		}
		return contextMenu.position;
	});

	// A hover menu shown again while it is open (the pointer went from
	// Create to Go to) is the same panel: it glides to its new place and
	// size, and only its rows change. The new rows and the new place arrive
	// in separate updates, so each run starts from where the panel is drawn
	// at that moment.
	const SWAP_MS = 180;
	const SWAP_EASE = 'cubic-bezier(0.2, 0, 0, 1)';
	type Box = { left: number; top: number; width: number; height: number };
	let drawn: Box | null = null;
	let drawnItems: unknown = null;
	let gliding: Animation | null = null;
	/** How long after the rows change the new place may still arrive. */
	const SWAP_SETTLE_MS = 100;
	let swapUntil = 0;
	/** The panel's layout box, which the entrance's scale does not change. */
	const boxOf = (el: HTMLElement): Box => ({ left: el.offsetLeft, top: el.offsetTop, width: el.offsetWidth, height: el.offsetHeight });
	$effect(() => {
		void menuPosition.x;
		void menuPosition.y;
		const items = contextMenu.items;
		if (!contextMenu.visible || !contextMenu.hoverOwned || !menuRef) {
			gliding?.cancel();
			gliding = null;
			drawn = null;
			drawnItems = null;
			swapUntil = 0;
			return;
		}
		const el = menuRef;
		// Mid-glide the start is the box in flight; at rest it is the box
		// last drawn, since the panel is already laid out for the new rows.
		const from = gliding?.playState === 'running' ? boxOf(el) : drawn;
		gliding?.cancel();
		gliding = null;
		const to = boxOf(el);
		const swapped = drawnItems !== null && drawnItems !== items;
		drawn = to;
		drawnItems = items;
		if (swapped) swapUntil = performance.now() + SWAP_SETTLE_MS;
		// A menu's first placement is not a swap: it opens where it belongs.
		if (!from || reducedMotion() || performance.now() > swapUntil) return;
		if (swapped) {
			for (const row of el.children) row.animate({ opacity: [0, 1] }, { duration: SWAP_MS, easing: 'ease-out' });
		}
		if (from.left === to.left && from.top === to.top && from.width === to.width && from.height === to.height) return;
		// Clipped while it changes size, so no scrollbar shows for a moment.
		const px = (b: Box) => ({ left: `${b.left}px`, top: `${b.top}px`, width: `${b.width}px`, height: `${b.height}px`, overflow: 'hidden' });
		gliding = el.animate([px(from), px(to)], { duration: SWAP_MS, easing: SWAP_EASE });
	});

	// Find the rect for a submenu's parent item
	function getItemRect(itemId: string): DOMRect | null {
		// Measured as the submenu opens: a row opened from the keyboard was
		// last measured when the menu mounted, before it was placed.
		const row = menuRef?.querySelector(`[data-item-id="${CSS.escape(itemId)}"]`);
		return row?.getBoundingClientRect() ?? itemRects.get(itemId) ?? null;
	}

	function handleBackdropClick(e: MouseEvent) {
		// Only close if clicking the backdrop itself
		if (e.target === e.currentTarget) {
			contextMenu.hide();
		}
	}

	function handleBackdropContextMenu(e: MouseEvent) {
		e.preventDefault();
		contextMenu.hide();
	}

	// Track item elements for submenu positioning
	function trackItemElement(itemId: string, element: HTMLElement | null) {
		if (element) {
			const rect = element.getBoundingClientRect();
			itemRects.set(itemId, rect);
			itemRects = itemRects; // Trigger reactivity
		}
	}

	// ---- Long-press → context menu (touch) -------------------------------
	// iOS WKWebView never fires `contextmenu` for touch, so every row action
	// gated behind right-click is unreachable on the phone. Synthesize one
	// after a still-press; it bubbles to the views' existing oncontextmenu
	// handlers, so this one hook covers Pages/Drive/Projects/etc. at once.
	const LONG_PRESS_MS = 450;
	const MOVE_TOLERANCE_PX = 10;
	let lpTimer: ReturnType<typeof setTimeout> | null = null;
	let lpTarget: EventTarget | null = null;
	let lpX = 0;
	let lpY = 0;

	function cancelLongPress() {
		if (lpTimer) {
			clearTimeout(lpTimer);
			lpTimer = null;
		}
		lpTarget = null;
	}

	function onPointerDown(e: PointerEvent) {
		if (e.pointerType !== 'touch' || !e.isPrimary || contextMenu.visible) return;
		// Don't fight iOS text selection / editor long-press behavior.
		const el = e.target as HTMLElement | null;
		if (el?.closest('input, textarea, [contenteditable="true"]')) return;
		lpTarget = e.target;
		lpX = e.clientX;
		lpY = e.clientY;
		lpTimer = setTimeout(() => {
			lpTimer = null;
			const target = lpTarget as HTMLElement | null;
			lpTarget = null;
			if (!target?.isConnected) return;
			const evt = new MouseEvent('contextmenu', {
				bubbles: true,
				cancelable: true,
				clientX: lpX,
				clientY: lpY
			});
			// preventDefault() from a handler (or the menu becoming visible)
			// means someone owned it — then eat what follows the lift, or it
			// would instantly close the menu via backdrop.
			const owned = !target.dispatchEvent(evt) || contextMenu.visible;
			if (owned) swallowLift();
		}, LONG_PRESS_MS);
	}

	function onPointerMove(e: PointerEvent) {
		if (!lpTimer) return;
		if (Math.hypot(e.clientX - lpX, e.clientY - lpY) > MOVE_TOLERANCE_PX) {
			cancelLongPress();
		}
	}

	let stopKeys: (() => void) | null = null;

	onMount(() => {
		stopKeys = listenForMenuKeys(contextMenu);
		window.addEventListener('pointerdown', onPointerDown, true);
		window.addEventListener('pointermove', onPointerMove, { passive: true });
		window.addEventListener('pointerup', cancelLongPress, true);
		window.addEventListener('pointercancel', cancelLongPress, true);
		window.addEventListener('scroll', cancelLongPress, true);
	});

	onDestroy(() => {
		if (typeof window !== 'undefined') {
			stopKeys?.();
			pointed?.release();
			window.removeEventListener('pointerdown', onPointerDown, true);
			window.removeEventListener('pointermove', onPointerMove);
			window.removeEventListener('pointerup', cancelLongPress, true);
			window.removeEventListener('pointercancel', cancelLongPress, true);
			window.removeEventListener('scroll', cancelLongPress, true);
			cancelLongPress();
		}
	});

	// Get items with submenus for rendering their submenus
	const itemsWithSubmenu = $derived(
		contextMenu.items.filter(item => item.submenu && contextMenu.openSubmenuId === item.id)
	);
</script>

{#if contextMenu.visible && mobileLayout.isMobile}
	<!-- The phone shows the same items as a bottom sheet, nearer the thumb.
	     Loaded when first shown, so the desktop's first paint never carries it. -->
	{#await import('./MenuSheet.svelte') then { default: MenuSheet }}
		<MenuSheet />
	{/await}
{:else if contextMenu.visible}
	<!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
	<div
		bind:this={backdropRef}
		class="context-menu-backdrop"
		class:hover-owned={contextMenu.hoverOwned}
		onclick={handleBackdropClick}
		oncontextmenu={handleBackdropContextMenu}
		out:release
	>
		<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
		<div
			bind:this={menuRef}
			onpointermove={trackPointer}
			use:glide={MENU_GLIDE}
			class="context-menu menu-glass"
			id={MENU_ID}
			style="top: {menuPosition.y}px; left: {menuPosition.x}px"
			style:transform-origin={origin}
			style:min-width={contextMenu.fitAnchor && contextMenu.anchor ? `${contextMenu.anchor.width}px` : undefined}
			out:floatOut
			role="menu"
			aria-label="Context menu"
			tabindex="-1"
			onclick={(e) => e.stopPropagation()}
		>
			{#each contextMenu.items as item, index (item.id)}
				{@const hasSubmenu = !!item.submenu}
				<div
					class="item-wrapper"
					use:trackItem={{ itemId: item.id, hasSubmenu }}
				>
					<ContextMenuItem
						{item}
						rowId={rowId(index)}
						focused={contextMenu.focusedIndex === index}
						onHover={() => {
							contextMenu.focusedIndex = index;
							// Onto a sibling row: its submenu, if one is open, goes, unless
							// the pointer is crossing this row on its way into the submenu.
							// Then it gets a moment to arrive, and arriving keeps it open.
							if (contextMenu.openSubmenuId && contextMenu.openSubmenuId !== item.id) {
								if (headedForSubmenu()) contextMenu.scheduleSubmenuClose(300);
								else contextMenu.leaveSubmenu();
							}
							// Update rect when hovering for submenu positioning
							const wrapper = document.querySelector(`[data-item-id="${item.id}"]`);
							if (wrapper) {
								itemRects.set(item.id, wrapper.getBoundingClientRect());
								itemRects = itemRects;
							}
						}}
					/>
				</div>
			{/each}
		</div>

		<!-- Render submenus -->
		{#each itemsWithSubmenu as item (item.id)}
			<ContextMenuSubmenu {item} parentRect={getItemRect(item.id)} />
		{/each}
	</div>
{/if}

<script module lang="ts">
	// Svelte action to track item elements
	function trackItem(node: HTMLElement, params: { itemId: string; hasSubmenu: boolean }) {
		node.setAttribute('data-item-id', params.itemId);
		return {
			update(newParams: { itemId: string; hasSubmenu: boolean }) {
				node.setAttribute('data-item-id', newParams.itemId);
			}
		};
	}
</script>

<style>
	@reference "../../../app.css";

	.context-menu-backdrop {
		position: fixed;
		inset: 0;
		z-index: var(--z-context-menu);
		background: transparent;
	}

	/* Opened by hover: what is under the backdrop stays live, so the pointer
	   can go on to the next row. The menu and its submenu still take it. */
	.context-menu-backdrop.hover-owned {
		pointer-events: none;
	}

	.context-menu-backdrop.hover-owned > :global(*) {
		pointer-events: auto;
	}

	.context-menu {
		position: fixed;
		border-radius: var(--radius-lg);
		padding: 4px;
		min-width: 180px;
		max-width: 280px;
		/* Keep clear of the Dynamic Island / home indicator on the phone, and
		   of the software keyboard, which WKWebView draws over the page
		   without shrinking `100dvh`. */
		max-height: calc(
			100dvh - var(--keyboard-inset, 0px) - max(16px, env(safe-area-inset-top)) -
				max(16px, env(safe-area-inset-bottom))
		);
		overflow-y: auto;
		animation: menu-fade-in var(--motion-enter) var(--ease-premium);
	}

	@keyframes menu-fade-in {
		from {
			opacity: 0;
			transform: scale(0.97);
		}
		to {
			opacity: 1;
			transform: scale(1);
		}
	}

	.item-wrapper {
		/* Wrapper for tracking item positions */
	}
</style>
