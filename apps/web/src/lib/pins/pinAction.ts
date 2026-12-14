/**
 * Pin and Unpin, as one menu entry any surface can add for a thing with a
 * URL: a sidebar row, a tab, a project row. One implementation, so the label,
 * the toggle and the error handling are the same everywhere.
 *
 * Not the same as a bookmark (`data_content_bookmark`, saved links from your
 * sources) or a project's items.
 */
import { toast } from 'svelte-sonner';
import { pinsStore } from '$lib/stores/pins.svelte';
import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { ownedRef } from '$lib/refs/identity.svelte';
import { isNewChat } from '$lib/components/chat/state/chatRoute';

export interface PinTarget {
	/** A route, or an absolute `http(s)` URL. */
	url: string;
	/** Kept only for a pin with no record behind it. A chat, page or project is named by itself. */
	label?: string | null;
	/** Iconify id. Same rule as `label`. */
	icon?: string | null;
}

/** A new chat has nothing behind it yet, so there is nothing to keep. */
export function canPin(url: string): boolean {
	return !!url && !isNewChat(url);
}

/** Pin or unpin, whichever applies. Resolves to whether it is pinned now. */
export async function togglePin(target: PinTarget): Promise<boolean> {
	const existing = pinsStore.getByUrl(target.url);
	if (existing) {
		await pinsStore.remove(existing.id);
		return false;
	}
	const owned = ownedRef(target.url);
	await pinsStore.add(target.url, owned ? null : (target.label ?? null), owned ? null : (target.icon ?? null));
	pinsStore.flash(target.url);
	return true;
}

/** The shared menu entry: Pin, or Unpin when it is pinned. Null where nothing can be pinned. */
export function pinMenuItem(target: PinTarget, opts: { dividerBefore?: boolean } = {}): ContextMenuItem | null {
	if (!canPin(target.url)) return null;
	const pinned = pinsStore.isPinned(target.url);
	return {
		id: 'pin',
		label: pinned ? 'Unpin' : 'Pin',
		icon: pinned ? 'mynaui:pin-solid' : 'mynaui:pin',
		dividerBefore: opts.dividerBefore ?? false,
		action: async () => {
			try {
				await togglePin(target);
			} catch (e) {
				toast.error(pinned ? "Your server couldn't unpin that" : "Your server couldn't pin that", {
					description: e instanceof Error ? e.message : 'Nothing changed. Try again',
				});
			}
		},
	};
}
