/**
 * A site is a skill with a view. This holds the two things a chat needs
 * when the assistant makes or rebuilds one: opening it beside the chat, and
 * telling a frame that is already showing it to load the new view.
 */
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
import { homeRoute, readAddress } from './routes';

class SiteBuilds {
	/** How many times each site's view was rebuilt in this session. A frame
	 *  reads its site's count, so a rebuild reloads it. */
	counts = $state<Record<string, number>>({});

	rebuilt(skillId: string) {
		this.counts[skillId] = (this.counts[skillId] ?? 0) + 1;
	}
}

export const siteBuilds = new SiteBuilds();

/**
 * Open a site in the side pane. Focus stays where it was, so a chat that is
 * building the site keeps the keyboard.
 */
export function openSiteBeside(skillId: string, name?: string) {
	windowShellStore.openRouteBeside(homeRoute(skillId, 'site'), name);
}

/**
 * What a chat does when the assistant has just made or rebuilt a site: load
 * the new view in any frame showing it, then open it the way the app opens
 * anything the assistant made: in the side pane beside the chat, which
 * opens to show it. Focus stays in the chat. A phone shows one view at a
 * time, and leaving the chat in the middle of a reply would lose the person's
 * place, so there the chat's own row is the way in.
 */
export function showBuiltSite(skillId: string, name?: string, from?: string) {
	siteBuilds.rebuilt(skillId);
	if (mobileLayout.isMobile) return;
	const focused = windowShellStore.focus;
	// A tab on screen that already shows the site, under any of its
	// addresses or on its Options, was just reloaded where it is. It comes
	// to the front of its surface, and no second tab is opened.
	const open = windowShellStore.findTab((t) => {
		const at = readAddress(t.route);
		return !!at && at.id === skillId;
	});
	if (open) windowShellStore.setActiveTab(open.tab.id);
	else windowShellStore.openRouteInSplitOrActive(homeRoute(skillId, 'site'), name, from);
	if (windowShellStore.focus !== focused) windowShellStore.setActivePane(focused === 'side' ? 'right' : 'left');
}
