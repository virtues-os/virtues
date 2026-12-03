<script lang="ts">
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import ContextMenuItem from './ContextMenuItem.svelte';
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

	let menuRef = $state<HTMLElement | null>(null);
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
			placement: contextMenu.placement as Placement,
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
		if (!visible) {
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

	// Compute actual position to use - use floating position when anchor provided, fallback to store position
	const menuPosition = $derived.by(() => {
		if (contextMenu.anchor) {
			return floating.state;
		}
		return contextMenu.position;
	});

	// Find the rect for a submenu's parent item
	function getItemRect(itemId: string): DOMRect | null {
		return itemRects.get(itemId) ?? null;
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
		class="context-menu-backdrop"
		onclick={handleBackdropClick}
		oncontextmenu={handleBackdropContextMenu}
		out:release
	>
		<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
		<div
			bind:this={menuRef}
			onpointermove={trackPointer}
			class="context-menu"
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
								else contextMenu.closeSubmenu();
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

	.context-menu {
		position: fixed;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-float);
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
