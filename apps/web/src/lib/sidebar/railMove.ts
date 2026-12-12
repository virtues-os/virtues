/**
 * The sidebar's icons move between the open sidebar and the hidden one's
 * rail (SidebarRail) instead of appearing fresh. Each icon carries
 * `data-rail-key` in both places. Before the switch its place is measured
 * where it shows now; after, the icon in the new place starts there and
 * slides home on the sidebar's curve and timing (themes.css,
 * --motion-sidebar), so it lands as the sidebar's edge does.
 * An icon with no place before, such as a project in a folded group, fades in.
 */
import { motionMs, tokenString } from '$lib/utils/motion';

const KEY = 'data-rail-key';

/** Where each icon under `root` stands now, skipping ones out of sight. */
export function railPlaces(root: ParentNode | null): Map<string, DOMRect> {
	const places = new Map<string, DOMRect>();
	if (!root) return places;
	for (const el of root.querySelectorAll<HTMLElement>(`[${KEY}]`)) {
		if (el.closest('[inert]')) continue;
		const r = el.getBoundingClientRect();
		if (r.width > 0 && r.height > 0) places.set(el.getAttribute(KEY)!, r);
	}
	return places;
}

/** Slide each icon under `root` from where it stood in `from` to where it is. */
export function railMove(root: ParentNode | null, from: Map<string, DOMRect>): void {
	if (!root || from.size === 0) return;
	if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
	const duration = motionMs('--motion-sidebar', 380);
	const easing = tokenString('--ease-sidebar', 'ease');
	for (const el of root.querySelectorAll<HTMLElement>(`[${KEY}]`)) {
		if (el.closest('[inert]')) continue;
		const was = from.get(el.getAttribute(KEY)!);
		if (!was) {
			el.animate([{ opacity: 0, transform: 'scale(0.8)' }, { opacity: 1, transform: 'none' }], { duration, easing });
			continue;
		}
		const now = el.getBoundingClientRect();
		const dx = was.left + was.width / 2 - (now.left + now.width / 2);
		const dy = was.top + was.height / 2 - (now.top + now.height / 2);
		if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) continue;
		el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], { duration, easing });
	}
}
