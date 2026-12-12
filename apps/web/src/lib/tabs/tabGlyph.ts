/**
 * The icon an item shows: on its side tab, and on the pill that follows the
 * pointer when the main header's name is dragged.
 */
import type { Tab } from '$lib/tabs/types';
import { identityOf, ownedRef } from '$lib/refs/identity.svelte';
import { kindIcon } from '$lib/utils/iconHelpers';

/** The icon of a kind of view that has no icon of its own. */
function defaultIcon(type: string): string {
	switch (type) {
		case 'chat':
			return 'atlas:chats';
		case 'history':
			return 'mynaui:clock-circle';
		case 'wiki':
			return 'mynaui:book';
		case 'wiki-list':
			return 'mynaui:list-check';
		case 'data-sources':
			return 'mynaui:database';
		case 'data-sources-add':
			return 'mynaui:plus-circle';
		case 'data-jobs':
			return 'mynaui:refresh';
		case 'storage':
			return 'mynaui:hard-drive';
		case 'usage':
			return 'mynaui:chart-bar';
		case 'profile':
			return 'mynaui:user-settings';
		default:
			return 'mynaui:file';
	}
}

/**
 * The thing's own icon wins over the tab's stamped one, which wins over the
 * kind's default. An emoji comes back as itself (`isEmoji` tells it apart).
 */
export function tabGlyph(tab: Tab): string {
	const own = identityOf(tab.route, { title: tab.label, icon: null, color: null }).icon;
	return own || (ownedRef(tab.route) ? kindIcon(tab.route) : tab.icon) || defaultIcon(tab.type);
}
