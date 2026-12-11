/**
 * Start opening a tab while the pointer rests on its link.
 *
 * Tabs open through the window shell, and each view fetches its data after it
 * mounts, so SvelteKit's own hover preload has nothing to load. Over the
 * relay every request costs a round trip, and a person or day page waits on
 * one GET before it asks for the rest. Starting that GET, and the view's code
 * chunk, during the hover takes one round trip off the open.
 *
 * Usage: `{@attach prefetchOnHover(route)}` on a row or link that opens
 * `route`. Only GETs are fired (`prefetchGet`), and the view's own request
 * takes the answer through `request()` in `$lib/api/client`.
 */

import type { Attachment } from 'svelte/attachments';
import { prefetchGet } from '$lib/api/client';
import { projectStore } from '$lib/stores/project.svelte';
import { loadView } from './lazy';
import { getComponent, parseRoute } from './registry';
import type { ParsedRoute, TabType } from './types';

/** A pointer that only passes over a row does not fire. */
const HOVER_DELAY_MS = 80;

const enc = encodeURIComponent;

/**
 * The GETs each view makes first on open, from the route alone. A path here
 * must match the view's own request exactly (path and query), or the answer
 * goes unused.
 */
const FIRST_GETS: Partial<Record<TabType, (route: ParsedRoute) => string[]>> = {
	// ProjectPage: its graph and previews (`getProjectGraph`,
	// `getProjectPreviews`), the set-aside insights it filters for this
	// project (`getNotes({ setAside: true })`), and the project itself unless
	// `projectStore` already has it.
	project: ({ entityId: id }) => {
		if (!id) return [];
		const rest = [`/projects/${enc(id)}/graph`, `/projects/${enc(id)}/previews`, '/notes?set_aside=true'];
		return projectStore.getCached(id) ? rest : [`/projects/${enc(id)}`, ...rest];
	},
	// WikiContent: `getPersonById`. The rest of the page waits on it.
	person: ({ entityId: id }) => (id ? [`/wiki/person/${enc(id)}`] : []),
	// DayPage: `getDayByDate`. Its sections wait on it.
	day: ({ entityId: id }) => (id?.startsWith('day_') ? [`/wiki/day/${enc(id.slice(4))}`] : []),
};

/** Warm the view for `route` and fire its first GETs. Never throws. */
export function prefetchRoute(route: string): void {
	let parsed: ParsedRoute;
	try {
		parsed = parseRoute(route);
	} catch {
		return;
	}
	// A failed chunk is the open's to report (TabContent), not the hover's.
	loadView(getComponent(parsed.type, !!parsed.entityId)).catch(() => {});
	for (const path of FIRST_GETS[parsed.type]?.(parsed) ?? []) prefetchGet(path);
}

/**
 * Prefetch `route` after the pointer rests on the element for a moment, or at
 * once on press. Touch does neither: a tap has no hover, and the press comes
 * too close to the click to gain anything.
 */
export function prefetchOnHover(route: string | null | undefined): Attachment<HTMLElement> {
	return (node) => {
		if (!route || /^[a-z]+:/i.test(route)) return;
		const target = route;
		let timer: ReturnType<typeof setTimeout> | undefined;
		const cancel = () => {
			clearTimeout(timer);
			timer = undefined;
		};
		const enter = (e: PointerEvent) => {
			if (e.pointerType === 'touch') return;
			cancel();
			timer = setTimeout(() => prefetchRoute(target), HOVER_DELAY_MS);
		};
		const press = (e: PointerEvent) => {
			if (e.pointerType === 'touch' || e.button !== 0) return;
			cancel();
			prefetchRoute(target);
		};
		node.addEventListener('pointerenter', enter);
		node.addEventListener('pointerleave', cancel);
		node.addEventListener('pointerdown', press);
		return () => {
			cancel();
			node.removeEventListener('pointerenter', enter);
			node.removeEventListener('pointerleave', cancel);
			node.removeEventListener('pointerdown', press);
		};
	};
}
