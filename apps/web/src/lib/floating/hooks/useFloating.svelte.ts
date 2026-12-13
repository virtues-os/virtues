/**
 * useFloating Hook
 *
 * Core positioning hook that wraps @floating-ui/dom.
 * Handles automatic repositioning on scroll/resize for HTMLElement anchors.
 * Placed with `floatingMiddleware`, which keeps above the software keyboard.
 */

import { computePosition, autoUpdate, arrow as arrowMiddleware } from '@floating-ui/dom';
import { floatingMiddleware, keyboardInset } from '../core/middleware';
import type { Anchor, FloatingOptions, FloatingState } from '../core/types';
import { isVirtualAnchor } from '../core/types';

export function useFloating(
	getAnchor: () => Anchor | null,
	getFloating: () => HTMLElement | null,
	getArrow: () => HTMLElement | null = () => null,
	options: FloatingOptions = {}
) {
	const {
		placement: placementOption = 'bottom-start',
		strategy = 'fixed',
		offset: offsetValue = 8,
		flip: enableFlip = true,
		shift: enableShift = true,
		padding = 8
	} = options;

	// A getter is read each time the anchor changes, for a surface whose
	// side depends on what opened it (the context menu).
	const placementNow = () => (typeof placementOption === 'function' ? placementOption() : placementOption);

	let state = $state<FloatingState>({
		x: 0,
		y: 0,
		placement: placementNow()
	});

	$effect(() => {
		const anchor = getAnchor();
		const floatingEl = getFloating();
		const arrowEl = getArrow();

		if (!anchor || !floatingEl) return;
		const placement = placementNow();

		// Capture for closure
		const floating = floatingEl;

		// Convert virtual anchor to Floating UI format
		const reference = isVirtualAnchor(anchor)
			? {
					getBoundingClientRect: () => ({
						x: anchor.x,
						y: anchor.y,
						top: anchor.y,
						left: anchor.x,
						bottom: anchor.y + anchor.height,
						right: anchor.x + anchor.width,
						width: anchor.width,
						height: anchor.height
					})
				}
			: anchor;

		// Build middleware stack
		const middleware = floatingMiddleware(
			{ offset: offsetValue, flip: enableFlip, shift: enableShift, padding },
			keyboardInset(),
		);
		if (arrowEl) middleware.push(arrowMiddleware({ element: arrowEl }));

		async function updatePosition() {
			const result = await computePosition(reference, floating, {
				placement,
				strategy,
				middleware
			});

			state = {
				x: result.x,
				y: result.y,
				placement: result.placement,
				arrowX: result.middlewareData.arrow?.x,
				arrowY: result.middlewareData.arrow?.y
			};
		}

		// For HTMLElement anchors, use autoUpdate for scroll/resize tracking
		if (!isVirtualAnchor(anchor)) {
			return autoUpdate(anchor, floating, updatePosition);
		} else {
			// Virtual anchors: compute once (context menus reposition on new show())
			updatePosition();
		}
	});

	return {
		get state() {
			return state;
		},
		get style() {
			return `position: ${strategy}; left: ${state.x}px; top: ${state.y}px;`;
		}
	};
}
