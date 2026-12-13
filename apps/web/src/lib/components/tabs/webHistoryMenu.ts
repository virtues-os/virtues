/**
 * The menu that holding or right-clicking Back or Forward opens on a web
 * page (ActionToolbar): the page's own history in that direction, nearest
 * first. Loaded on first use, so the app's first paint does not carry it.
 */
import { contextMenu } from '$lib/stores/contextMenu.svelte';
import { webPages } from '$lib/stores/webPages.svelte';
import { siteOf } from '$lib/utils/webAddress';

/** Show page `id`'s Back or Forward list under `el`. False when the list is empty. */
export async function showWebHistory(el: HTMLElement, id: string, dir: 'back' | 'forward'): Promise<boolean> {
	const lists = await webPages.history(id);
	const list = (dir === 'back' ? lists?.back : lists?.forward) ?? [];
	if (!list.length) return false;
	const r = el.getBoundingClientRect();
	contextMenu.show(
		{ x: r.left, y: r.bottom + 4 },
		list.slice(0, 12).map((item, i) => ({
			id: `web-${dir}-${i}`,
			label: item.title || siteOf(item.url),
			description: siteOf(item.url),
			action: () => webPages.goIndex(id, dir === 'back' ? -(i + 1) : i + 1),
		})),
		{ anchor: { x: r.left, y: r.top, width: r.width, height: r.height }, placement: 'bottom-start' }
	);
	return true;
}
