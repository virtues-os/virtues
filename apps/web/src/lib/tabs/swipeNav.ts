/**
 * The rules for a two-finger swipe going Back or Forward in a pane. The Mac
 * app sends the finger travel (src-tauri/src/swipe_nav.rs). SwipeNav.svelte
 * draws the arrow and calls these.
 */

export type SwipeDir = 'back' | 'forward';

/** Finger travel, in points, at which letting go moves the pane. */
export const COMMIT_PX = 110;
/** Travel before the swipe is read as sideways or as a scroll. */
const DECIDE_PX = 8;
/** How much more sideways than vertical a swipe must be. */
const SIDEWAYS_RATIO = 1.5;

/**
 * Which way a swipe goes, once it has moved far enough to tell. Fingers to the
 * right go back, as in Safari. `null` means wait for more travel.
 */
export function swipeAxis(dx: number, dy: number): SwipeDir | 'scroll' | null {
	if (Math.hypot(dx, dy) < DECIDE_PX) return null;
	if (Math.abs(dx) < SIDEWAYS_RATIO * Math.abs(dy)) return 'scroll';
	return dx > 0 ? 'back' : 'forward';
}

/** How far along the swipe is, from 0 to 1. Travel the other way counts as 0. */
export function swipeProgress(dir: SwipeDir, dx: number): number {
	const toward = dir === 'back' ? dx : -dx;
	return Math.min(1, Math.max(0, toward / COMMIT_PX));
}

/**
 * Whether something under the pointer would scroll sideways for this swipe.
 * It gets the swipe instead of the pane: a wide table, a code block, a strip
 * of photos. Fingers to the right scroll toward the start.
 */
export function scrollsSideways(start: Element | null, dir: SwipeDir): boolean {
	for (let el = start; el && el !== document.documentElement; el = el.parentElement) {
		if (el.scrollWidth <= el.clientWidth + 1) continue;
		const overflow = getComputedStyle(el).overflowX;
		if (overflow !== 'auto' && overflow !== 'scroll') continue;
		if (dir === 'back' ? el.scrollLeft > 0 : el.scrollLeft + el.clientWidth < el.scrollWidth - 1) {
			return true;
		}
	}
	return false;
}

/** Whether a key press is Back (⌘[) or Forward (⌘]). Typing in a field keeps
 *  the keys, since the editors use ⌘[ and ⌘] to move list items. */
export function shortcutDir(e: KeyboardEvent): SwipeDir | null {
	if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.defaultPrevented) return null;
	if (e.key !== '[' && e.key !== ']') return null;
	const t = e.target;
	if (t instanceof HTMLElement && (t.isContentEditable || t.closest('input, textarea, select, [contenteditable]'))) {
		return null;
	}
	return e.key === '[' ? 'back' : 'forward';
}

/** Mouse buttons 4 and 5 (`button` 3 and 4) are Back and Forward. */
export function mouseButtonDir(button: number): SwipeDir | null {
	return button === 3 ? 'back' : button === 4 ? 'forward' : null;
}
